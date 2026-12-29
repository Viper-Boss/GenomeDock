// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Daily BT upload quota arithmetic (pure functions; the sampler loop that
//! uses them lives in the service layer).
//!
//! aria2 reports a cumulative `uploadLength` per GID which resets when a
//! task is re-added or the engine restarts. We therefore persist the last
//! sample per download and only ever add non-negative *deltas* to the
//! current local day's counter.

use chrono::{DateTime, Duration, Local, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};

/// Delta between two cumulative samples, handling counter resets.
pub fn upload_delta(last_sample: u64, current: u64) -> u64 {
    if current >= last_sample {
        current - last_sample
    } else {
        // counter reset (new GID / engine restart): everything is new
        current
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quota {
    /// None = unlimited (must be chosen explicitly by the user)
    pub bytes: Option<u64>,
}

impl Quota {
    pub fn reached(&self, used: u64) -> bool {
        matches!(self.bytes, Some(q) if used >= q)
    }

    pub fn remaining(&self, used: u64) -> Option<u64> {
        self.bytes.map(|q| q.saturating_sub(used))
    }

    /// Restrict the entire engine, not each torrent. Leave one 16 KiB peer
    /// block in reserve, then pace the remaining budget over four normal
    /// sample periods. The RPC rate is not a physical wire-byte guarantee.
    pub fn guard(&self, used: u64, requested_bps: u64) -> UploadGuard {
        let Some(left) = self.remaining(used) else {
            return UploadGuard {
                blocked: false,
                limit_bps: requested_bps,
            };
        };
        let spendable = left.saturating_sub(RESERVE_BYTES);
        // aria2 interprets zero as unlimited. Only the explicit unlimited
        // case above can pass it through. Pause BT as well when blocked.
        let paced = (spendable / 8).max(1);
        UploadGuard {
            blocked: spendable == 0,
            limit_bps: if requested_bps == 0 {
                paced
            } else {
                requested_bps.min(paced)
            },
        }
    }
}

pub const RESERVE_BYTES: u64 = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadGuard {
    pub blocked: bool,
    pub limit_bps: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuotaStatus {
    pub local_date: String,
    pub timezone: String,
    pub used_bytes: u64,
    pub quota_bytes: Option<u64>,
    pub remaining_bytes: Option<u64>,
    pub reached: bool,
    pub bt_blocked: bool,
    pub effective_upload_bps: u64,
    pub next_reset: String,
    pub percent: Option<f64>,
}

pub fn local_date_of<Tz: TimeZone>(t: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    t.format("%Y-%m-%d").to_string()
}

pub fn now_local() -> DateTime<Local> {
    Local::now()
}

pub fn timezone_label(t: &DateTime<Local>) -> String {
    t.format("%:z").to_string()
}

/// Next local midnight after `t`.
pub fn next_reset(t: &DateTime<Local>) -> DateTime<Local> {
    let tomorrow = t.date_naive() + Duration::days(1);
    let naive = tomorrow.and_time(NaiveTime::MIN);
    Local
        .from_local_datetime(&naive)
        .earliest()
        .unwrap_or_else(|| *t + Duration::hours(24))
}

pub fn status(t: &DateTime<Local>, used: u64, quota: Quota) -> QuotaStatus {
    status_with_speed(t, used, quota, 0)
}

pub fn status_with_speed(t: &DateTime<Local>, used: u64, quota: Quota, requested_bps: u64) -> QuotaStatus {
    let guard = quota.guard(used, requested_bps);
    QuotaStatus {
        local_date: local_date_of(t),
        timezone: timezone_label(t),
        used_bytes: used,
        quota_bytes: quota.bytes,
        remaining_bytes: quota.remaining(used),
        reached: quota.reached(used),
        bt_blocked: guard.blocked,
        effective_upload_bps: guard.limit_bps,
        next_reset: next_reset(t).to_rfc3339(),
        percent: quota.bytes.map(|q| {
            if q == 0 {
                100.0
            } else {
                (used as f64 / q as f64 * 100.0).min(100.0)
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deltas_handle_resets() {
        assert_eq!(upload_delta(100, 150), 50);
        assert_eq!(upload_delta(100, 100), 0);
        assert_eq!(upload_delta(100, 30), 30, "counter reset counts new bytes only");
    }

    #[test]
    fn quota_rules() {
        let q = Quota { bytes: Some(1000) };
        assert!(!q.reached(999));
        assert!(q.reached(1000));
        assert_eq!(q.remaining(1200), Some(0));
        let zero = Quota { bytes: Some(0) };
        assert!(zero.reached(0), "0 B quota means seeding is disabled");
        let unlimited = Quota { bytes: None };
        assert!(!unlimited.reached(u64::MAX));
    }

    #[test]
    fn finite_budget_never_selects_aria2_unlimited() {
        let quota = Quota {
            bytes: Some(RESERVE_BYTES + 8000),
        };
        assert_eq!(quota.guard(0, 0).limit_bps, 1000);
        assert_eq!(quota.guard(4000, 700).limit_bps, 500);
        assert_eq!(quota.guard(0, 200).limit_bps, 200);
        assert_eq!(
            quota.guard(7999, 0),
            UploadGuard {
                blocked: false,
                limit_bps: 1
            }
        );
        for used in [8000, 8001, 20_000_000, u64::MAX] {
            assert_eq!(
                quota.guard(used, 0),
                UploadGuard {
                    blocked: true,
                    limit_bps: 1
                }
            );
        }
        assert!(Quota { bytes: Some(0) }.guard(0, 0).blocked);
        assert_eq!(Quota { bytes: None }.guard(u64::MAX, 0).limit_bps, 0);
        assert_eq!(Quota { bytes: None }.guard(u64::MAX, 42).limit_bps, 42);
        let s = status_with_speed(&Local::now(), 8000, quota, 0);
        assert!(s.bt_blocked && !s.reached);
        assert_eq!(s.remaining_bytes, Some(RESERVE_BYTES));
    }

    #[test]
    fn reset_is_next_midnight() {
        let t = Local::now();
        let r = next_reset(&t);
        assert!(r > t);
        assert!(r - t <= Duration::hours(25));
        assert_eq!(r.format("%H:%M").to_string(), "00:00");
        let s = status(&t, 500, Quota { bytes: Some(1000) });
        assert_eq!(s.percent, Some(50.0));
        assert_eq!(s.remaining_bytes, Some(500));
    }
}

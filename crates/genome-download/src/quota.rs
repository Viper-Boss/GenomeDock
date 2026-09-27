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
}

#[derive(Debug, Clone, Serialize)]
pub struct QuotaStatus {
    pub local_date: String,
    pub timezone: String,
    pub used_bytes: u64,
    pub quota_bytes: Option<u64>,
    pub remaining_bytes: Option<u64>,
    pub reached: bool,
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
    QuotaStatus {
        local_date: local_date_of(t),
        timezone: timezone_label(t),
        used_bytes: used,
        quota_bytes: quota.bytes,
        remaining_bytes: quota.remaining(used),
        reached: quota.reached(used),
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

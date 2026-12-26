// SPDX-License-Identifier: AGPL-3.0-only
//! Admission and sizing estimates, not hard RSS limits.
use super::*;
use crate::settings::{PerformanceSettings, KEY_PERFORMANCE};

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub(crate) struct Plan {
    pub threads: u32,
    pub sort_mib: u32,
    pub batch_mb: u32,
    pub estimated_mib: u64,
    pub available_mib: u64,
}

impl Plan {
    pub async fn for_job(ctx: &Ctx, bases: u64) -> AppResult<Self> {
        Self::preview(&ctx.app, bases, ctx.threads()).await
    }
    pub(crate) async fn preview(app: &App, bases: u64, threads: u32) -> AppResult<Self> {
        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        let mut free = sys.available_memory();
        if let Some(cg) = sys.cgroup_limits() {
            free = free.min(cg.free_memory);
        }
        let settings: PerformanceSettings = app.get_setting(KEY_PERFORMANCE).await?;
        let cores = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(1);
        let cap = threads.min(settings.effective_threads(None));
        Self::size(free >> 20, bases, cores, settings.cpu_jobs, cap)
    }

    fn size(free: u64, bases: u64, cores: u32, slots: u32, cap: u32) -> AppResult<Self> {
        // Leave 20% (at least 256 MiB) to the OS. A single reference index is
        // required for comparable MAPQ; never split it to evade this check.
        let usable = free.saturating_sub((free / 5).max(256));
        let fixed = bases.saturating_mul(4).div_ceil(1 << 20).saturating_add(256);
        let share = (cores / slots.clamp(1, 16)).saturating_sub(1).max(1);
        let budget = usable.saturating_sub(fixed);
        if budget < 256 {
            return Err(AppError::new(ErrorCode::Conflict).with_messages(
                format!("内存不足，当前可用 {free} MiB，估计至少需要 {} MiB，另需系统余量。请关闭其他任务后重试",fixed+256),
                format!("Low memory: {free} MiB available. Estimate at least {} MiB plus OS headroom. Free memory and retry.",fixed+256)
            ));
        }
        let sort_mib = if budget >= 1536 {
            512
        } else if budget >= 768 {
            256
        } else {
            64
        };
        let batch_mb = if budget >= 1536 {
            32
        } else if budget >= 768 {
            16
        } else {
            4
        };
        let overhead = u64::from(sort_mib + 16 * batch_mb);
        let threads = share
            .min(cap.max(1))
            .min(((budget - overhead) / 128).clamp(1, 32) as u32);
        Ok(Self {
            threads,
            sort_mib,
            batch_mb,
            estimated_mib: fixed + overhead + 128 * u64::from(threads),
            available_mib: free,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn budget_limits_workers_sort_and_batch() {
        let low = Plan::size(770, 2000, 16, 1, 16).unwrap();
        assert_eq!((low.threads, low.sort_mib, low.batch_mb), (1, 64, 4));
        let high = Plan::size(32768, 3_100_000_000, 16, 2, 16).unwrap();
        assert_eq!(high.threads, 7);
        assert!(high.estimated_mib < high.available_mib);
        assert_eq!(Plan::size(32768, 1000, 64, 1, 2).unwrap().threads, 2);
        assert!(Plan::size(4096, 3_100_000_000, 16, 1, 16).is_err());
        assert!(Plan::size(0, 1, 1, 1, 1).is_err());
    }
}

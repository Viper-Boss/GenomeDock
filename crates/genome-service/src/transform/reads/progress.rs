// SPDX-License-Identifier: AGPL-3.0-only
//! One blocking worker per invocation, one async observer owned by its caller.
//! Counts refer to original payload bytes, not compressed ZIP size or metadata.
use super::{blocking, AppResult, Ctx, FResult, ProgressKind};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, OnceLock,
    },
    time::Duration,
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Inspect,
    Write,
    Verify,
    Recovered,
}

impl Phase {
    fn label(self) -> &'static str {
        match self {
            Self::Inspect => "FASTQ · 检查读段与配对 / Check reads and pairs",
            Self::Write => "ZIP · 写入原始文件 / Archive original files",
            Self::Recovered => "SHA-256 · 核对已解包文件 / Check extracted files",
            Self::Verify => "ZIP · 读回并核对 / Verify archived files",
        }
    }
}

#[derive(Default)]
pub(super) struct Meter {
    pub(super) cancel: CancellationToken,
    initial: OnceLock<(Phase, u64)>,
    verifying: AtomicBool,
    processed: AtomicU64,
    verified: AtomicU64,
    changed: Notify,
}

impl Meter {
    pub(super) fn new(cancel: CancellationToken) -> Self {
        Self {
            cancel,
            ..Self::default()
        }
    }

    pub(super) fn inspect(&self, bytes: u64) {
        self.initial.get_or_init(|| (Phase::Inspect, bytes));
        self.changed.notify_one();
    }

    pub(super) fn archive(&self, bytes: u64) {
        self.initial.get_or_init(|| (Phase::Write, bytes));
        self.changed.notify_one();
    }

    pub(super) fn recovered(&self, bytes: u64) {
        self.initial.get_or_init(|| (Phase::Recovered, bytes));
        self.changed.notify_one();
    }

    pub(super) fn read_back(&self) {
        self.verifying.store(true, Ordering::Release);
        self.changed.notify_one();
    }

    pub(super) fn advance(&self, bytes: usize) {
        let counter = if self.verifying.load(Ordering::Relaxed) {
            &self.verified
        } else {
            &self.processed
        };
        counter.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(super) fn counts(&self) -> (u64, u64) {
        (
            self.processed.load(Ordering::Relaxed),
            self.verified.load(Ordering::Relaxed),
        )
    }
}

#[derive(Default)]
struct Observer {
    previous: Option<(Phase, u64)>,
}

// A stream may be fully buffered before the worker checks the gzip footer,
// zip CRC, output sync, or metadata. Do not announce completion prematurely.
fn fraction(done: u64, total: u64, complete: bool) -> Option<f64> {
    if done < total {
        Some(done as f64 / total as f64)
    } else if complete && done == total {
        Some(1.)
    } else {
        None
    }
}

impl Observer {
    async fn report(&mut self, ctx: &Ctx, meter: &Meter, success: bool) {
        let Some(&(initial, total)) = meter.initial.get() else {
            return;
        };
        let verifying = meter.verifying.load(Ordering::Acquire);
        // Drain both transitions even for small files that finish in one tick.
        if !matches!(self.previous, Some((Phase::Verify, _))) {
            self.phase(
                ctx,
                initial,
                meter.processed.load(Ordering::Relaxed),
                total,
                verifying || success,
            )
            .await;
        }
        if verifying {
            self.phase(
                ctx,
                Phase::Verify,
                meter.verified.load(Ordering::Relaxed),
                total,
                success,
            )
            .await;
        }
    }

    async fn phase(&mut self, ctx: &Ctx, phase: Phase, done: u64, total: u64, complete: bool) {
        if self.previous.is_none_or(|(old, _)| old != phase) {
            let fraction = (total != 0).then_some(0.);
            ctx.stage(phase.label(), ProgressKind::Exact, fraction).await;
            ctx.update_exact_progress(fraction, 0).await;
            self.previous = Some((phase, 0));
        }
        if !complete && self.previous == Some((phase, done)) {
            return;
        }
        if let Some(f) = fraction(done, total, complete) {
            ctx.update_exact_progress(Some(f), done).await;
            self.previous = Some((phase, done));
        }
    }
}

pub(super) async fn run<T: Send + 'static>(
    ctx: &Ctx,
    work: impl FnOnce(&Meter) -> AppResult<T> + Send + 'static,
) -> FResult<T> {
    let meter = Arc::new(Meter::new(ctx.cancel.clone()));
    let worker = meter.clone();
    let result = blocking(ctx, move |_| work(&worker));
    tokio::pin!(result);
    let mut observer = Observer::default();
    loop {
        tokio::select! {
            value = &mut result => {
                if value.is_ok() && !ctx.cancel.is_cancelled() {
                    observer.report(ctx, &meter, true).await;
                }
                return value;
            }
            _ = meter.changed.notified() => {},
            _ = tokio::time::sleep(Duration::from_millis(750)) => {},
        }
        if !ctx.cancel.is_cancelled() {
            observer.report(ctx, &meter, false).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_bytes_and_empty_payloads_wait_for_completion() {
        assert_eq!(fraction(0, 100, false), Some(0.));
        assert_eq!(fraction(50, 100, false), Some(0.5));
        for n in [0, 123, 1u64 << 42] {
            assert_eq!(fraction(n, n, false), None);
            assert_eq!(fraction(n, n, true), Some(1.));
            assert_eq!(fraction(n + 1, n, true), None);
        }
    }

    #[test]
    fn extracted_checks_use_one_pass_even_for_empty_payloads() {
        for n in [0, 32768] {
            let meter = Meter::default();
            meter.recovered(n);
            meter.advance(n as usize);
            assert!(matches!(meter.initial.get(), Some(&(Phase::Recovered, total)) if total == n));
            assert_eq!(meter.counts(), (n, 0));
            assert!(!meter.verifying.load(Ordering::Relaxed));
        }
    }

    #[test]
    fn counters_stay_independent_across_many_small_entries() {
        let meter = Meter::default();
        meter.archive(40_000);
        for _ in 0..40_000 {
            meter.advance(1);
        }
        meter.read_back();
        meter.advance(12_345);
        assert_eq!(meter.counts(), (40_000, 12_345));
        meter.advance(27_655);
        assert_eq!(meter.counts(), (40_000, 40_000));
    }
}

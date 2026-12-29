// SPDX-License-Identifier: AGPL-3.0-only
//! Random handles are scoped to a service, never in URLs.
use super::*;
use std::{collections::HashMap, sync::Mutex, time::Instant};
use tokio::sync::Semaphore;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    action: String,
    run_id: Option<String>,
}
fn conflict() -> AppError {
    AppError::new(ErrorCode::Conflict)
}
#[derive(Default)]
struct State {
    phase: &'static str,
    started: Option<Instant>,
    scan: Option<Instant>,
    chrom: Option<u8>,
    chromosomes: usize,
    total: u64,
    resumed: usize,
    completed: usize,
    committed: u64,
    processed: u64,
    skipped: u64,
    checked_bytes: u64,
    check_bytes: u64,
    path: Option<PathBuf>,
    elapsed: u64,
}
impl State {
    fn view(&self) -> Value {
        let elapsed = self.started.map_or(self.elapsed, |t| t.elapsed().as_secs());
        let eta = self.scan.and_then(|t| {
            let spent = t.elapsed().as_secs_f64();
            let progress = self.processed.saturating_sub(self.skipped);
            if spent < 2.
                || progress == 0
                || self.total <= self.processed
                || !matches!(self.phase, "scanning" | "verifying")
            {
                return None;
            }
            Some(((self.total - self.processed) as f64 * spent / progress as f64).ceil() as u64)
        });
        json!({"phase":self.phase,"chrom":self.chrom,"processed":self.processed,"total":self.total,
 "completed":self.completed,"chromosomes":self.chromosomes,"resumed":self.resumed,"elapsed_seconds":elapsed,
 "eta_seconds":eta,"check_bytes":self.check_bytes,"checked_bytes":self.checked_bytes})
    }
}
#[derive(Default)]
struct Entry {
    state: Mutex<State>,
    stop: CancellationToken,
}
impl Entry {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn signal(&self, action: &str) -> AppResult<Value> {
        let mut s = self.lock();
        match action {
            "status" => {}
            "pause" if s.path.is_some() && matches!(s.phase, "scanning" | "verifying") => {
                s.phase = "pausing";
                self.stop.cancel();
            }
            "cancel" if s.phase != "paused" => {
                s.phase = "cancelling";
                self.stop.cancel();
                if let Some(path) = &s.path {
                    chip_alignment::remove_saved(path)?;
                }
            }
            _ => return Err(conflict()),
        }
        Ok(s.view())
    }
}
pub(crate) struct Registry {
    pub(super) slot: Semaphore,
    entries: Mutex<HashMap<String, Arc<Entry>>>,
}
impl Default for Registry {
    fn default() -> Self {
        Self {
            slot: Semaphore::new(1),
            entries: Default::default(),
        }
    }
}
impl Registry {
    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Entry>>> {
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }
}
fn valid_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok() && matches!(id.len(), 32 | 36)
}
pub async fn control(app: &Arc<App>, req: Control) -> AppResult<Value> {
    let reg = &app.chip_runs;
    if req.action == "purge" && req.run_id.is_none() {
        let _permit = reg.slot.try_acquire().map_err(|_| conflict())?;
        let deleted = chip_alignment::purge(app)?;
        reg.entries().clear();
        return Ok(json!({"deleted":deleted}));
    }
    let id = req.run_id.filter(|id| valid_id(id)).ok_or_else(conflict)?;
    if req.action == "discard" {
        let _permit = reg.slot.try_acquire().map_err(|_| conflict())?;
        let mut entries = reg.entries();
        {
            let s = entries.get(&id).ok_or_else(conflict)?.lock();
            if s.phase != "paused" {
                return Err(conflict());
            }
            chip_alignment::remove_saved(s.path.as_ref().ok_or_else(conflict)?)?;
        }
        entries.remove(&id);
        return Ok(json!({"discarded":true}));
    }
    let entry = reg.entries().get(&id).cloned();
    match entry {
        Some(e) => e.signal(&req.action),
        None if req.action == "status" => Ok(State {
            phase: "idle",
            ..Default::default()
        }
        .view()),
        None => Err(conflict()),
    }
}
pub(in crate::genome::kinship) struct Run<'a> {
    reg: &'a Registry,
    id: String,
    entry: Arc<Entry>,
    pub(in crate::genome::kinship) save: bool,
}
impl Drop for Run<'_> {
    fn drop(&mut self) {
        let mut all = self.reg.entries();
        if self.entry.lock().phase != "paused" {
            all.remove(&self.id);
        }
    }
}
impl<'a> Run<'a> {
    pub(super) fn new(reg: &'a Registry, id: Option<String>, save: bool) -> AppResult<Self> {
        if save && id.is_none() {
            return Err(conflict());
        }
        let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
        let mut entries = reg.entries();
        if !valid_id(&id) || entries.contains_key(&id) {
            return Err(conflict());
        }
        if entries.len() >= 64 {
            let oldest = entries
                .iter()
                .min_by_key(|(_, e)| e.lock().scan)
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest {
                entries.remove(&k);
            }
        }
        let entry = Arc::new(Entry::default());
        {
            let mut s = entry.lock();
            s.started = Some(Instant::now());
            s.phase = "starting";
        }
        entries.insert(id.clone(), entry.clone());
        Ok(Self { reg, id, entry, save })
    }
    pub(super) async fn execute(&self, work: impl std::future::Future<Output = AppResult<Value>>) -> AppResult<Value> {
        let result = tokio::select! {
        biased;
        _=self.entry.stop.cancelled()=>Err(interrupted()),
        result=work=>result
        };
        let mut s = self.entry.lock();
        if s.phase == "pausing" {
            s.phase = "paused";
            s.chrom = None;
            s.processed = s.committed;
            s.elapsed = s.started.take().map_or(0, |t| t.elapsed().as_secs());
            return Ok(json!({"paused":true,"completed":s.completed,"chromosomes":s.chromosomes}));
        }
        if s.phase == "cancelling" {
            return Err(interrupted());
        }
        result
    }
    pub(in crate::genome::kinship) fn checking(&self, done: u64, total: u64) -> AppResult<()> {
        let mut s = self.entry.lock();
        if self.entry.stop.is_cancelled() {
            return Err(interrupted());
        }
        s.phase = "checking";
        s.checked_bytes = done;
        s.check_bytes = total;
        Ok(())
    }
    pub(in crate::genome::kinship) fn begin(
        &self,
        total: u64,
        chromosomes: usize,
        path: Option<&Path>,
        skipped: u64,
        resumed: usize,
    ) -> AppResult<()> {
        if let Some(p) = path {
            self.reg
                .entries()
                .retain(|key, e| key == &self.id || e.lock().path.as_deref() != Some(p));
        }
        let mut s = self.entry.lock();
        if self.entry.stop.is_cancelled() {
            return Err(interrupted());
        }
        s.total = total;
        s.chromosomes = chromosomes;
        s.path = path.map(Path::to_owned);
        s.skipped = skipped;
        s.resumed = resumed;
        s.completed = resumed;
        s.processed = skipped;
        s.committed = skipped;
        s.phase = "scanning";
        s.scan = Some(Instant::now());
        Ok(())
    }
    pub(in crate::genome::kinship) fn update(&self, chrom: u8, offset: usize, verify: bool) -> AppResult<()> {
        let mut s = self.entry.lock();
        if self.entry.stop.is_cancelled() {
            return Err(interrupted());
        }
        s.chrom = Some(chrom);
        s.phase = if verify { "verifying" } else { "scanning" };
        s.processed = s.committed + offset as u64;
        Ok(())
    }
    pub(in crate::genome::kinship) fn commit(&self, save: impl FnOnce() -> AppResult<()>) -> AppResult<()> {
        let mut s = self.entry.lock();
        if self.entry.stop.is_cancelled() {
            return Err(interrupted());
        }
        save()?;
        s.committed = s.processed;
        s.completed += 1;
        #[cfg(test)]
        if s.completed == 1 && chip_alignment::should_pause(&self.id) {
            s.phase = "pausing";
            self.entry.stop.cancel();
            return Err(interrupted());
        }
        if s.completed == s.chromosomes {
            s.phase = "finishing";
        }
        Ok(())
    }
    pub(super) fn finish(&self) -> AppResult<()> {
        let s = self.entry.lock();
        if self.entry.stop.is_cancelled() {
            return Err(interrupted());
        }
        if let Some(path) = &s.path {
            chip_alignment::remove_saved(path)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn status_accounts_only_for_fresh_work_and_cancel_interrupts_the_future() {
        let registry = Registry::default();
        let run = Run::new(&registry, None, false).unwrap();
        run.begin(120, 3, None, 80, 2).unwrap();
        assert!(run.entry.signal("pause").is_err());
        assert_eq!(run.entry.signal("status").unwrap()["eta_seconds"], Value::Null);
        run.entry.lock().scan = Some(Instant::now() - Duration::from_secs(5));
        run.update(3, 10, false).unwrap();
        let v = run.entry.signal("status").unwrap();
        assert_eq!(v["processed"], 90);
        assert!((15..=17).contains(&v["eta_seconds"].as_u64().unwrap()));
        run.entry.signal("cancel").unwrap();
        assert_eq!(
            run.execute(std::future::pending()).await.unwrap_err().code,
            ErrorCode::JobInterrupted
        );
        drop(run);
        assert!(registry.entries().is_empty());
    }
}

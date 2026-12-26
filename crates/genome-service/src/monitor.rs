// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Resource monitor (CPU / memory / disk I/O), like a small task manager.
//! It only samples while jobs are running; the UI shows the panel only
//! while samples are arriving and hides it when the monitor goes idle.

use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;
use sysinfo::{Disks, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

const HISTORY: usize = 180;

#[derive(Debug, Clone, Serialize)]
pub struct ProcSample {
    pub job_id: String,
    pub pid: u32,
    pub name: String,
    /// Percent of the whole machine (0–100), like Windows Task Manager.
    pub cpu_percent: f32,
    pub memory_bytes: u64,
    pub read_bps: u64,
    pub write_bps: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MonitorSample {
    pub time: String,
    pub cpu_percent: f32,
    pub cpu_count: usize,
    pub memory_used: u64,
    pub memory_total: u64,
    pub disk_read_bps: u64,
    pub disk_write_bps: u64,
    pub processes: Vec<ProcSample>,
    pub active_jobs: usize,
}

struct State {
    sys: System,
    disks: Disks,
    last: Instant,
    history: VecDeque<MonitorSample>,
}

pub struct Monitor {
    state: Mutex<State>,
    job_pids: Mutex<HashMap<String, Vec<u32>>>,
}

impl Default for Monitor {
    fn default() -> Self {
        Self::new()
    }
}

impl Monitor {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        Monitor {
            state: Mutex::new(State {
                sys,
                disks: Disks::new_with_refreshed_list(),
                last: Instant::now(),
                history: VecDeque::new(),
            }),
            job_pids: Mutex::new(HashMap::new()),
        }
    }

    pub fn register_job(&self, job_id: &str, pids: Vec<u32>) {
        self.job_pids
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(job_id.to_string(), pids);
    }

    pub fn unregister_job(&self, job_id: &str) {
        self.job_pids.lock().unwrap_or_else(|p| p.into_inner()).remove(job_id);
    }

    pub fn clear_history(&self) {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).history.clear();
    }

    pub fn history(&self) -> Vec<MonitorSample> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .history
            .iter()
            .cloned()
            .collect()
    }

    /// Cumulative bytes read by a tracked process from the latest monitor sample.
    pub fn process_total_read_bytes(&self, pid: u32) -> Option<u64> {
        let st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let b = st.sys.process(Pid::from_u32(pid))?.disk_usage().total_read_bytes;
        (b > 0).then_some(b)
    }

    /// Best-effort streaming input progress (0.0–0.99).
    /// Uses exact fd offset on Linux (`/proc/<pid>/fdinfo`) and falls back to
    /// cumulative process read bytes on Windows / macOS.
    pub fn input_progress(&self, pid: u32, input: &Path, input_size: u64) -> Option<f64> {
        if input_size == 0 {
            return None;
        }
        if let Some(pos) = input_position(pid, input) {
            return Some((pos as f64 / input_size as f64).min(0.99));
        }
        let read = self.process_total_read_bytes(pid).or_else(|| process_read_bytes(pid))?;
        estimate_fraction(read, input_size)
    }

    /// Take one sample (call roughly once per second).
    pub fn sample(&self, active_jobs: usize) -> MonitorSample {
        let jobs: Vec<(String, Vec<u32>)> = self
            .job_pids
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let dt = st.last.elapsed().as_secs_f64().max(0.2);
        st.last = Instant::now();
        st.sys.refresh_cpu_usage();
        st.sys.refresh_memory();
        st.disks.refresh(true);
        let (mut dr, mut dw) = (0u64, 0u64);
        for d in st.disks.list() {
            let u = d.usage();
            dr += u.read_bytes;
            dw += u.written_bytes;
        }
        let pids: Vec<Pid> = jobs
            .iter()
            .flat_map(|(_, p)| p.iter().map(|&x| Pid::from_u32(x)))
            .collect();
        if !pids.is_empty() {
            st.sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&pids),
                true,
                ProcessRefreshKind::nothing().with_cpu().with_memory().with_disk_usage(),
            );
        }
        let ncpu = st.sys.cpus().len().max(1);
        let mut processes = Vec::new();
        for (job_id, list) in &jobs {
            for &pid in list {
                if let Some(p) = st.sys.process(Pid::from_u32(pid)) {
                    let u = p.disk_usage();
                    processes.push(ProcSample {
                        job_id: job_id.clone(),
                        pid,
                        name: p.name().to_string_lossy().to_string(),
                        cpu_percent: p.cpu_usage() / ncpu as f32,
                        memory_bytes: p.memory(),
                        read_bps: (u.read_bytes as f64 / dt) as u64,
                        write_bps: (u.written_bytes as f64 / dt) as u64,
                    });
                }
            }
        }
        let s = MonitorSample {
            time: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            cpu_percent: st.sys.global_cpu_usage(),
            cpu_count: ncpu,
            memory_used: st.sys.used_memory(),
            memory_total: st.sys.total_memory(),
            disk_read_bps: (dr as f64 / dt) as u64,
            disk_write_bps: (dw as f64 / dt) as u64,
            processes,
            active_jobs,
        };
        if st.history.len() >= HISTORY {
            st.history.pop_front();
        }
        st.history.push_back(s.clone());
        s
    }
}

/// Convert cumulative bytes read vs. input file size into an estimated fraction.
pub fn estimate_fraction(read_bytes: u64, input_size: u64) -> Option<f64> {
    if read_bytes == 0 || input_size == 0 {
        return None;
    }
    Some((read_bytes as f64 / input_size as f64).min(0.99))
}

/// Byte offset a process has reached in `input` (Linux: /proc fdinfo).
/// Used for an *estimated* progress of streaming conversions.
pub fn input_position(pid: u32, input: &Path) -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let fd_dir = format!("/proc/{pid}/fd");
        for e in std::fs::read_dir(&fd_dir).ok()?.flatten() {
            if std::fs::read_link(e.path()).ok().as_deref() == Some(input) {
                let info =
                    std::fs::read_to_string(format!("/proc/{pid}/fdinfo/{}", e.file_name().to_string_lossy())).ok()?;
                return info
                    .lines()
                    .find_map(|l| l.strip_prefix("pos:"))
                    .and_then(|v| v.trim().parse().ok());
            }
        }
        None
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (pid, input);
        None
    }
}

/// Cumulative bytes read by a process (all platforms; includes other files).
pub fn process_read_bytes(pid: u32) -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let io = std::fs::read_to_string(format!("/proc/{pid}/io")).ok()?;
        io.lines()
            .find_map(|l| l.strip_prefix("rchar:"))
            .and_then(|v| v.trim().parse().ok())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let mut sys = System::new();
        let p = Pid::from_u32(pid);
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[p]),
            true,
            ProcessRefreshKind::nothing().with_disk_usage(),
        );
        sys.process(p).map(|x| x.disk_usage().total_read_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_self() {
        let m = Monitor::new();
        m.register_job("j", vec![std::process::id()]);
        std::thread::sleep(std::time::Duration::from_millis(250));
        let s = m.sample(1);
        assert!(s.memory_total > 0);
        assert_eq!(s.processes.len(), 1);
        assert_eq!(m.history().len(), 1);
        m.unregister_job("j");
        assert!(m.sample(0).processes.is_empty());
    }

    #[test]
    fn estimate_fraction_handles_bounds() {
        assert_eq!(estimate_fraction(0, 100), None);
        assert_eq!(estimate_fraction(50, 0), None);
        assert_eq!(estimate_fraction(0, 0), None);
        assert_eq!(estimate_fraction(25, 100), Some(0.25));
        assert_eq!(estimate_fraction(150, 100), Some(0.99));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_fd_position() {
        use std::io::Read;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.bin");
        std::fs::write(&p, vec![0u8; 10_000]).unwrap();
        let mut f = std::fs::File::open(&p).unwrap();
        let mut buf = [0u8; 1234];
        f.read_exact(&mut buf).unwrap();
        let canon = genome_core::paths::canonical(&p).unwrap();
        assert_eq!(input_position(std::process::id(), &canon), Some(1234));
        assert!(process_read_bytes(std::process::id()).unwrap() > 0);
    }
}

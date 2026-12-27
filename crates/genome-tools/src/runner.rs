// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Structured process execution. Arguments are always passed as an argv
//! vector — never through a shell — so user supplied paths cannot inject
//! commands. Pipelines (`a | b`) are wired with OS pipes and have
//! `pipefail` semantics. Cancellation terminates only the processes this
//! runner started (own process group on Unix, Win32 Job Object on Windows),
//! never other system processes.

use genome_core::paths::redact_path;
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio_util::sync::CancellationToken;

const STDERR_TAIL_LINES: usize = 200;
const STDOUT_CAPTURE_LIMIT: usize = 64 << 20;

#[derive(Debug, Clone)]
pub struct ToolCommand {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub envs: Vec<(OsString, OsString)>,
    pub cwd: Option<PathBuf>,
    /// Redirect stdout to this file (created exclusively; never overwrites).
    pub stdout_file: Option<PathBuf>,
}

impl ToolCommand {
    pub fn new(program: impl AsRef<Path>) -> Self {
        Self {
            program: program.as_ref().to_path_buf(),
            args: Vec::new(),
            envs: Vec::new(),
            cwd: None,
            stdout_file: None,
        }
    }

    pub fn arg(mut self, a: impl AsRef<OsStr>) -> Self {
        self.args.push(a.as_ref().to_os_string());
        self
    }

    pub fn args<I, S>(mut self, it: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.args.extend(it.into_iter().map(|s| s.as_ref().to_os_string()));
        self
    }

    pub fn env(mut self, k: impl AsRef<OsStr>, v: impl AsRef<OsStr>) -> Self {
        self.envs.push((k.as_ref().to_os_string(), v.as_ref().to_os_string()));
        self
    }

    pub fn current_dir(mut self, d: impl AsRef<Path>) -> Self {
        self.cwd = Some(d.as_ref().to_path_buf());
        self
    }

    pub fn stdout_to(mut self, p: impl AsRef<Path>) -> Self {
        self.stdout_file = Some(p.as_ref().to_path_buf());
        self
    }

    /// Human readable, path-redacted command line for the job log.
    pub fn summary(&self) -> String {
        let prog = self
            .program
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut parts = vec![prog];
        for a in &self.args {
            parts.push(redact_arg(&a.to_string_lossy()));
        }
        if self.stdout_file.is_some() {
            parts.push("> [file]".into());
        }
        parts.join(" ")
    }
}

fn redact_arg(a: &str) -> String {
    let p = Path::new(a);
    if p.is_absolute() || a.contains('/') || a.contains('\\') {
        "[file]".to_owned()
    } else {
        a.to_string()
    }
}

pub fn pipeline_summary(cmds: &[ToolCommand]) -> String {
    cmds.iter().map(ToolCommand::summary).collect::<Vec<_>>().join(" | ")
}

/// Do not flash a console window for child processes on Windows.
pub fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Keeps spawned child processes tied to a single lifetime/cancellation scope.
/// On Windows this uses a Win32 Job Object with
/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` so grandchild processes are terminated
/// on cancel or if GenomeDock exits unexpectedly.
#[cfg(windows)]
pub struct ProcessTreeGuard {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
// SAFETY: A Win32 Job Object handle may be shared and closed across threads.
unsafe impl Send for ProcessTreeGuard {}
#[cfg(windows)]
unsafe impl Sync for ProcessTreeGuard {}

#[cfg(windows)]
impl Default for ProcessTreeGuard {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
impl ProcessTreeGuard {
    pub fn new() -> Self {
        use std::mem::size_of;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return Self { handle: null_mut() };
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            tracing::debug!("failed to configure Windows Job Object limit");
        }
        Self { handle }
    }

    pub fn assign(&self, pid: u32) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};
        if self.handle.is_null() {
            return;
        }
        let proc_handle = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
        if !proc_handle.is_null() {
            let _ = unsafe { AssignProcessToJobObject(self.handle, proc_handle) };
            unsafe { CloseHandle(proc_handle) };
        }
    }

    pub fn terminate(&self) {
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        if !self.handle.is_null() {
            unsafe {
                let _ = TerminateJobObject(self.handle, 1);
            }
        }
    }
}

#[cfg(windows)]
impl Drop for ProcessTreeGuard {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(not(windows))]
#[derive(Default)]
pub struct ProcessTreeGuard;

#[cfg(not(windows))]
impl ProcessTreeGuard {
    pub fn new() -> Self {
        Self
    }

    pub fn assign(&self, _pid: u32) {}

    pub fn terminate(&self) {}
}

#[derive(Debug, Clone)]
pub struct RunOutput {
    /// Exit code of the first failing process (pipefail), or 0.
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr_tail: Vec<String>,
}

impl RunOutput {
    pub fn success(&self) -> bool {
        self.code == 0
    }

    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).to_string()
    }
}

#[derive(Debug, Clone)]
pub enum RunError {
    Cancelled { stderr_tail: Vec<String> },
    InvalidOutput,
    Spawn(String),
    Io(String),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Cancelled { .. } => write!(f, "cancelled"),
            RunError::InvalidOutput => write!(f, "tool output did not pass verification"),
            RunError::Spawn(e) => write!(f, "failed to start engine: {e}"),
            RunError::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

type Tail = Arc<Mutex<VecDeque<String>>>;

fn push_tail(tail: &Tail, line: String) {
    let mut t = tail.lock().unwrap_or_else(|p| p.into_inner());
    if t.len() >= STDERR_TAIL_LINES {
        t.pop_front();
    }
    t.push_back(line);
}

/// Run a single command or a pipeline.
///
/// * `redact` — strings (typically full input/output paths) replaced by
///   their redacted form in captured stderr.
/// * `on_start` — receives the PIDs once all processes are running
///   (used for per-task resource monitoring).
pub async fn run(
    cmds: Vec<ToolCommand>,
    cancel: CancellationToken,
    redact: Vec<String>,
    on_start: impl FnOnce(Vec<u32>),
) -> Result<RunOutput, RunError> {
    run_with_stdout(cmds, cancel, redact, on_start, None).await
}

/// Bounded, non-blocking consumer of a pipeline's last stdout. Returning
/// false rejects the output. No bytes go into the normal log/capture buffer.
pub trait StdoutSink: Send + 'static {
    fn consume(&mut self, chunk: &[u8]) -> bool;
    fn finish(self: Box<Self>) -> bool;
}

pub async fn run_with_stdout(
    cmds: Vec<ToolCommand>,
    cancel: CancellationToken,
    redact: Vec<String>,
    on_start: impl FnOnce(Vec<u32>),
    mut sink: Option<Box<dyn StdoutSink>>,
) -> Result<RunOutput, RunError> {
    assert!(!cmds.is_empty(), "empty pipeline");
    if sink.is_some() && cmds.last().is_some_and(|cmd| cmd.stdout_file.is_some()) {
        return Err(RunError::Io("conflicting stdout destinations".into()));
    }
    let tail: Tail = Arc::new(Mutex::new(VecDeque::new()));
    let redact = Arc::new(
        redact
            .into_iter()
            .filter(|r| !r.is_empty())
            .map(|r| {
                let red = redact_path(Path::new(&r));
                (r, red)
            })
            .collect::<Vec<_>>(),
    );
    let guard = ProcessTreeGuard::new();
    let mut children: Vec<Child> = Vec::new();
    let mut readers = Vec::new();
    let mut prev_stdout: Option<Stdio> = None;
    let n = cmds.len();

    for (i, c) in cmds.iter().enumerate() {
        let mut cmd = Command::new(&c.program);
        cmd.args(&c.args).kill_on_drop(true);
        for (k, v) in &c.envs {
            cmd.env(k, v);
        }
        if let Some(d) = &c.cwd {
            cmd.current_dir(d);
        }
        cmd.stdin(prev_stdout.take().unwrap_or_else(Stdio::null));
        if i + 1 < n {
            cmd.stdout(Stdio::piped());
        } else if let Some(f) = &c.stdout_file {
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(f)
                .map_err(|e| RunError::Io(format!("{}: {e}", redact_path(f))))?;
            cmd.stdout(Stdio::from(file));
        } else {
            cmd.stdout(Stdio::piped());
        }
        cmd.stderr(Stdio::piped());
        #[cfg(unix)]
        cmd.process_group(0);
        hide_console(&mut cmd);

        let mut child = match cmd.spawn() {
            Ok(ch) => ch,
            Err(e) => {
                guard.terminate();
                for ch in &mut children {
                    let _ = ch.start_kill();
                }
                return Err(RunError::Spawn(format!("{}: {e}", c.summary())));
            }
        };
        if let Some(pid) = child.id() {
            guard.assign(pid);
        }
        if i + 1 < n {
            let out = child.stdout.take().expect("piped stdout");
            prev_stdout = Some(
                out.try_into()
                    .map_err(|e: std::io::Error| RunError::Io(e.to_string()))?,
            );
        }
        if let Some(err) = child.stderr.take() {
            let tail = tail.clone();
            let redact = redact.clone();
            let label = c
                .program
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            readers.push(tokio::spawn(async move {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(mut l)) = lines.next_line().await {
                    for (full, red) in redact.iter() {
                        if l.contains(full.as_str()) {
                            l = l.replace(full.as_str(), red);
                        }
                    }
                    push_tail(&tail, if n > 1 { format!("[{label}] {l}") } else { l });
                }
            }));
        }
        children.push(child);
    }

    on_start(children.iter().filter_map(|c| c.id()).collect());

    // Capture stdout of the last process concurrently to avoid pipe stalls.
    let rejected = CancellationToken::new();
    let stop = rejected.clone();
    let stdout_task = children.last_mut().and_then(|c| c.stdout.take()).map(|mut out| {
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let mut chunk = vec![0u8; 64 * 1024];
            loop {
                match out.read(&mut chunk).await {
                    Ok(0) => break,
                    Err(_) => return Err(RunError::Io("cannot read tool output".into())),
                    Ok(k) => {
                        if let Some(sink) = sink.as_mut() {
                            if !sink.consume(&chunk[..k]) {
                                stop.cancel();
                                return Err(RunError::InvalidOutput);
                            }
                        } else if buf.len() < STDOUT_CAPTURE_LIMIT {
                            buf.extend_from_slice(&chunk[..k]);
                        }
                    }
                }
            }
            if sink.is_some_and(|s| !s.finish()) {
                return Err(RunError::InvalidOutput);
            }
            Ok(buf)
        })
    });

    let codes = {
        let wait_all = futures_util::future::join_all(children.iter_mut().map(|ch| ch.wait()));
        tokio::select! {
            res = wait_all => Some(res),
            _ = cancel.cancelled() => None,
            _ = rejected.cancelled() => None,
        }
    };
    let Some(codes) = codes else {
        terminate(&mut children, &guard).await;
        for r in readers {
            let _ = r.await;
        }
        if let Some(task) = stdout_task {
            task.abort();
        }
        if !cancel.is_cancelled() {
            return Err(RunError::InvalidOutput);
        }
        let t = tail.lock().unwrap_or_else(|p| p.into_inner()).iter().cloned().collect();
        return Err(RunError::Cancelled { stderr_tail: t });
    };

    for r in readers {
        let _ = r.await;
    }
    let stdout = match stdout_task {
        Some(t) => t.await.map_err(|_| RunError::Io("output reader stopped".into()))?,
        None => Ok(Vec::new()),
    };
    let mut code = 0;
    let mut sigpipe_only = false;
    for c in codes {
        let c = c.map_err(|e| RunError::Io(e.to_string()))?;
        let v = c.code().unwrap_or(-1);
        if v != 0 && code == 0 {
            if is_sigpipe(&c) {
                sigpipe_only = true;
            } else {
                code = v;
            }
        }
    }
    if code == 0 && sigpipe_only {
        code = -1;
    }
    // Preserve a real engine exit failure if it caused a short stream.
    let stdout = if code != 0 && !rejected.is_cancelled() {
        stdout.unwrap_or_default()
    } else {
        stdout?
    };
    let stderr_tail = tail.lock().unwrap_or_else(|p| p.into_inner()).iter().cloned().collect();
    Ok(RunOutput {
        code,
        stdout,
        stderr_tail,
    })
}

fn is_sigpipe(status: &std::process::ExitStatus) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.signal() == Some(libc::SIGPIPE)
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        false
    }
}

/// Graceful stop then forced kill after a timeout.
async fn terminate(children: &mut [Child], guard: &ProcessTreeGuard) {
    #[cfg(unix)]
    for ch in children.iter() {
        if let Some(pid) = ch.id() {
            // Signal the child's own process group only.
            unsafe {
                libc::killpg(pid as libc::pid_t, libc::SIGTERM);
            }
        }
    }
    #[cfg(not(unix))]
    {
        guard.terminate();
        for ch in children.iter_mut() {
            let _ = ch.start_kill();
        }
    }
    #[cfg(unix)]
    let _ = guard;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    for ch in children.iter_mut() {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if tokio::time::timeout(remaining, ch.wait()).await.is_err() {
            #[cfg(unix)]
            if let Some(pid) = ch.id() {
                unsafe {
                    libc::killpg(pid as libc::pid_t, libc::SIGKILL);
                }
            }
            let _ = ch.start_kill();
            let _ = ch.wait().await;
        }
    }
}

#[cfg(test)]
#[tokio::test]
async fn streams_without_retaining_stdout() {
    // Use the test binary's deterministic list output without a shell.
    struct Total(usize);
    impl StdoutSink for Total {
        fn consume(&mut self, chunk: &[u8]) -> bool {
            let Some(left) = self.0.checked_sub(chunk.len()) else {
                return false;
            };
            self.0 = left;
            true
        }
        fn finish(self: Box<Self>) -> bool {
            self.0 == 0
        }
    }
    let command = || vec![ToolCommand::new(std::env::current_exe().unwrap()).args(["--list", "runner::"])];
    let output = run(command(), CancellationToken::new(), vec![], |_| {}).await.unwrap();
    assert!(output.success() && !output.stdout.is_empty());
    let expected = output.stdout.len();
    for length in [expected, expected - 1, expected + 1] {
        let result = run_with_stdout(
            command(),
            CancellationToken::new(),
            vec![],
            |_| {},
            Some(Box::new(Total(length))),
        )
        .await;
        if length == expected {
            let output = result.unwrap();
            assert!(output.success() && output.stdout.is_empty());
        } else {
            assert!(matches!(result, Err(RunError::InvalidOutput)));
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str) -> ToolCommand {
        ToolCommand::new("/bin/sh").arg("-c").arg(script)
    }

    #[tokio::test]
    async fn captures_stdout_and_stderr() {
        let out = run(
            vec![sh("echo hello; echo oops /secret/dir/file.bam >&2")],
            CancellationToken::new(),
            vec!["/secret/dir/file.bam".into()],
            |_| {},
        )
        .await
        .unwrap();
        assert!(out.success());
        assert_eq!(out.stdout_text().trim(), "hello");
        assert_eq!(out.stderr_tail, vec!["oops …/dir/file.bam".to_string()]);
    }

    #[tokio::test]
    async fn pipeline_with_pipefail() {
        let out = run(
            vec![sh("printf 'a\\nb\\n'"), ToolCommand::new("/usr/bin/wc").arg("-l")],
            CancellationToken::new(),
            vec![],
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(out.stdout_text().trim(), "2");
        let out = run(
            vec![sh("exit 3"), ToolCommand::new("/bin/cat")],
            CancellationToken::new(),
            vec![],
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(out.code, 3);
    }

    #[tokio::test]
    async fn stdout_file_never_overwrites() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("o.txt");
        run(
            vec![sh("echo x").stdout_to(&f)],
            CancellationToken::new(),
            vec![],
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "x\n");
        let e = run(
            vec![sh("echo y").stdout_to(&f)],
            CancellationToken::new(),
            vec![],
            |_| {},
        )
        .await;
        assert!(matches!(e, Err(RunError::Io(_))));
    }

    #[tokio::test]
    async fn cancellation_kills_children() {
        let token = CancellationToken::new();
        let t2 = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            t2.cancel();
        });
        let start = std::time::Instant::now();
        let r = run(vec![sh("sleep 30")], token, vec![], |pids| assert_eq!(pids.len(), 1)).await;
        assert!(matches!(r, Err(RunError::Cancelled { .. })));
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn pipeline_exits_promptly_when_downstream_fails() {
        let start = std::time::Instant::now();
        let out = run(
            vec![sh("while :; do echo x || exit 0; sleep 0.02; done"), sh("exit 7")],
            CancellationToken::new(),
            vec![],
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(out.code, 7);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn summary_redacts_paths() {
        let c =
            ToolCommand::new("/opt/x/samtools").args(["view", "-T", "/home/me/ref/GRCh38.fa", "/home/me/data/s.cram"]);
        assert_eq!(c.summary(), "samtools view -T [file] [file]");
    }
}

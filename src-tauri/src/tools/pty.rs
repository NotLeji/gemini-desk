use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nix::sys::signal::{killpg, Signal};
use nix::unistd::Pid;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use regex::Regex;
use serde::Serialize;
use tokio::sync::Notify;

use crate::error::AppError;
use crate::tools::ToolEventSink;

const MAX_OUTPUT_BYTES: usize = 10 * 1024;
const HEAD_SLICE_BYTES: usize = 4 * 1024;
const TAIL_SLICE_BYTES: usize = 4 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct PtyRunResult {
    pub task_id: String,
    pub status: String,
    pub exit_code: Option<i32>,
    pub output: String,
    pub truncated: bool,
    pub spill_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PtyTaskSummary {
    pub task_id: String,
    pub session_id: String,
    pub command: String,
    pub status: String,
    pub exit_code: Option<i32>,
}

struct TaskState {
    session_id: String,
    command: String,
    pid: Option<u32>,
    finished: bool,
    killed: bool,
    exit_code: Option<i32>,
    output: String,
    writer: Option<Box<dyn Write + Send>>,
    _master: Option<Box<dyn MasterPty + Send>>,
}

#[derive(Clone)]
struct TaskHandle {
    id: String,
    state: Arc<Mutex<TaskState>>,
    notify: Arc<Notify>,
}

#[derive(Clone, Default)]
pub struct PtyTaskManager {
    tasks: Arc<Mutex<HashMap<String, TaskHandle>>>,
}

impl PtyTaskManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn run_command(
        &self,
        session_id: &str,
        command: &str,
        cwd: &Path,
        is_daemon: bool,
        hold_duration: Duration,
        sink: Option<Arc<dyn ToolEventSink>>,
    ) -> Result<PtyRunResult, AppError> {
        let task_id = uuid::Uuid::new_v4().to_string();
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| AppError::Internal(format!("openpty failed: {err}")))?;

        let mut cmd = CommandBuilder::new("bash");
        cmd.args(["-lc", command]);
        cmd.cwd(cwd);
        cmd.env("TERM", "xterm-256color");

        let mut child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|err| AppError::Internal(format!("spawn_command failed: {err}")))?;
        drop(pair.slave);

        let pid = child.process_id();
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|err| AppError::Internal(format!("pty reader failed: {err}")))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|err| AppError::Internal(format!("pty writer failed: {err}")))?;

        let handle = TaskHandle {
            id: task_id.clone(),
            state: Arc::new(Mutex::new(TaskState {
                session_id: session_id.to_string(),
                command: command.to_string(),
                pid,
                finished: false,
                killed: false,
                exit_code: None,
                output: String::new(),
                writer: Some(writer),
                _master: Some(pair.master),
            })),
            notify: Arc::new(Notify::new()),
        };

        {
            let mut map = self
                .tasks
                .lock()
                .map_err(|err| AppError::Internal(format!("tasks mutex poisoned: {err}")))?;
            map.insert(task_id.clone(), handle.clone());
        }
        if let Some(ref s) = sink {
            s.on_task_status(&task_id, command, "running");
        }

        let reader_handle = handle.clone();
        let reader_task_id = task_id.clone();
        let reader_command = command.to_string();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let chunk = String::from_utf8_lossy(&buf[..n]).into_owned();
                        if let Some(ref s) = sink {
                            s.on_tool_stdout(&reader_task_id, &strip_ansi(&chunk));
                        }
                        if let Ok(mut st) = reader_handle.state.lock() {
                            st.output.push_str(&chunk);
                        }
                    }
                }
            }

            let exit_code = child
                .wait()
                .ok()
                .map(|status| i32::try_from(status.exit_code()).unwrap_or(-1));
            let mut was_killed = false;
            if let Ok(mut st) = reader_handle.state.lock() {
                st.finished = true;
                was_killed = st.killed;
                if st.killed {
                    st.exit_code = exit_code.or(Some(-9));
                } else {
                    st.exit_code = exit_code;
                }
                st.writer.take();
                st._master.take();
            }
            if let Some(ref s) = sink {
                s.on_task_status(
                    &reader_task_id,
                    &reader_command,
                    if was_killed { "killed" } else { "finished" },
                );
            }
            reader_handle.notify.notify_waiters();
        });

        if is_daemon {
            return snapshot_handle(&handle);
        }

        wait_with_hold(&handle, hold_duration).await;
        snapshot_handle(&handle)
    }

    pub async fn task_status(
        &self,
        task_id: &str,
        hold_duration: Duration,
    ) -> Result<PtyRunResult, AppError> {
        let handle = self.get_handle(task_id)?;
        wait_with_hold(&handle, hold_duration).await;
        snapshot_handle(&handle)
    }

    pub fn list_tasks(&self, session_id: Option<&str>) -> Result<Vec<PtyTaskSummary>, AppError> {
        let map = self
            .tasks
            .lock()
            .map_err(|err| AppError::Internal(format!("tasks mutex poisoned: {err}")))?;
        let mut out = Vec::new();
        for handle in map.values() {
            let st = handle
                .state
                .lock()
                .map_err(|err| AppError::Internal(format!("task state poisoned: {err}")))?;
            if let Some(sid) = session_id {
                if st.session_id != sid {
                    continue;
                }
            }
            out.push(PtyTaskSummary {
                task_id: handle.id.clone(),
                session_id: st.session_id.clone(),
                command: st.command.clone(),
                status: status_label(&st).to_string(),
                exit_code: st.exit_code,
            });
        }
        Ok(out)
    }

    pub fn send_input(&self, task_id: &str, input: &str) -> Result<PtyRunResult, AppError> {
        let handle = self.get_handle(task_id)?;
        {
            let mut st = handle
                .state
                .lock()
                .map_err(|err| AppError::Internal(format!("task state poisoned: {err}")))?;
            if st.finished {
                return Err(AppError::InvalidInput("task already finished".into()));
            }
            let writer = st
                .writer
                .as_mut()
                .ok_or_else(|| AppError::InvalidInput("task stdin closed".into()))?;
            writer.write_all(input.as_bytes())?;
            writer.flush()?;
        }
        snapshot_handle(&handle)
    }

    pub fn kill_task(&self, task_id: &str) -> Result<PtyRunResult, AppError> {
        let handle = self.get_handle(task_id)?;
        kill_handle(&handle);
        snapshot_handle(&handle)
    }

    pub fn kill_all(&self) {
        if let Ok(map) = self.tasks.lock() {
            for handle in map.values() {
                kill_handle(handle);
            }
        }
    }

    fn get_handle(&self, task_id: &str) -> Result<TaskHandle, AppError> {
        let map = self
            .tasks
            .lock()
            .map_err(|err| AppError::Internal(format!("tasks mutex poisoned: {err}")))?;
        map.get(task_id)
            .cloned()
            .ok_or_else(|| AppError::InvalidInput(format!("unknown task_id: {task_id}")))
    }
}

fn kill_handle(handle: &TaskHandle) {
    if let Ok(mut st) = handle.state.lock() {
        if st.finished {
            return;
        }
        st.killed = true;
        if let Some(pid) = st.pid {
            if let Ok(raw_pid) = i32::try_from(pid) {
                let _ = killpg(Pid::from_raw(raw_pid), Signal::SIGKILL);
            }
        }
        st.writer.take();
        st._master.take();
    }
    handle.notify.notify_waiters();
}

async fn wait_with_hold(handle: &TaskHandle, hold_duration: Duration) {
    if hold_duration.is_zero() {
        return;
    }
    let deadline = Instant::now() + hold_duration;
    loop {
        let notified = handle.notify.notified();
        if handle.state.lock().map(|st| st.finished).unwrap_or(true) {
            return;
        }
        let now = Instant::now();
        if now >= deadline {
            return;
        }
        let _ = tokio::time::timeout(deadline - now, notified).await;
    }
}

fn status_label(st: &TaskState) -> &'static str {
    if st.killed {
        "killed"
    } else if st.finished {
        "exited"
    } else {
        "running"
    }
}

fn snapshot_handle(handle: &TaskHandle) -> Result<PtyRunResult, AppError> {
    let (status, exit_code, raw_output) = {
        let st = handle
            .state
            .lock()
            .map_err(|err| AppError::Internal(format!("task state poisoned: {err}")))?;
        (
            status_label(&st).to_string(),
            st.exit_code,
            st.output.clone(),
        )
    };
    let clean = strip_ansi(&raw_output);
    let (output, truncated, spill_path) = cap_output_with_spill(&handle.id, &clean);
    Ok(PtyRunResult {
        task_id: handle.id.clone(),
        status,
        exit_code,
        output,
        truncated,
        spill_path,
    })
}

pub fn strip_ansi(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let csi_re = Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]").ok();
    let osc_re = Regex::new(r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)").ok();
    let step1 = match csi_re {
        Some(re) => re.replace_all(&normalized, "").into_owned(),
        None => normalized,
    };
    match osc_re {
        Some(re) => re.replace_all(&step1, "").into_owned(),
        None => step1,
    }
}

fn cap_output_with_spill(task_id: &str, clean: &str) -> (String, bool, Option<String>) {
    if clean.len() <= MAX_OUTPUT_BYTES {
        return (clean.to_string(), false, None);
    }
    let spill_file: PathBuf = std::env::temp_dir().join(format!("gemini-desk-pty-{task_id}.log"));
    let spill_str = if fs::write(&spill_file, clean).is_ok() {
        Some(spill_file.display().to_string())
    } else {
        None
    };

    let head_end = floor_char_boundary(clean, HEAD_SLICE_BYTES);
    let tail_start = ceil_char_boundary(clean, clean.len().saturating_sub(TAIL_SLICE_BYTES));
    let notice = match &spill_str {
        Some(p) => format!("\n... [output truncated; full log: {p}] ...\n"),
        None => "\n... [output truncated] ...\n".to_string(),
    };
    let capped = format!("{}{}{}", &clean[..head_end], notice, &clean[tail_start..]);
    (capped, true, spill_str)
}

fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_pty_short_command_completes_within_hold() {
        let ws = std::env::temp_dir().join(format!("gd-pty-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&ws).expect("mkdir");
        let mgr = PtyTaskManager::new();
        let res = mgr
            .run_command(
                "sess-1",
                "echo hello_gemini",
                &ws,
                false,
                Duration::from_secs(5),
                None,
            )
            .await
            .expect("run");
        assert_eq!(res.status, "exited");
        assert_eq!(res.exit_code, Some(0));
        assert!(res.output.contains("hello_gemini"));
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn test_strip_ansi_and_cap_spill() {
        let dirty = "\x1b[32mgreen\x1b[0m\r\nplain";
        assert_eq!(strip_ansi(dirty), "green\nplain");
        let big = "a".repeat(MAX_OUTPUT_BYTES + 2048);
        let (capped, truncated, spill) = cap_output_with_spill("test-spill", &big);
        assert!(truncated);
        assert!(capped.len() < big.len());
        if let Some(path) = spill {
            assert!(Path::new(&path).exists());
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(windows)]
use anyhow::bail;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    sync::{broadcast, Mutex, Notify, RwLock},
};
use uuid::Uuid;

const MAX_LOG_LINES: usize = 2000;
/// Maximum total lifetime for a background shell job before watchdog terminates its process tree.
const DEFAULT_MAX_JOB_RUNTIME_SEC: u64 = 300;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobOutputLine {
    pub seq: u64,
    pub stream: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Running,
    Exited,
    Killed,
    TimedOut,
}

struct ProcessTreeGuard {
    #[cfg(windows)]
    job_handle: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(unix)]
    pgid: i32,
}

unsafe impl Send for ProcessTreeGuard {}
unsafe impl Sync for ProcessTreeGuard {}

impl Drop for ProcessTreeGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            if !self.job_handle.is_null() {
                windows_sys::Win32::Foundation::CloseHandle(self.job_handle);
            }
        }
        #[cfg(unix)]
        unsafe {
            if self.pgid > 0 {
                libc::killpg(self.pgid, libc::SIGKILL);
            }
        }
    }
}

struct JobInner {
    id: String,
    command: String,
    status: JobStatus,
    exit_code: Option<i32>,
    next_seq: u64,
    logs: VecDeque<JobOutputLine>,
    guard: Option<ProcessTreeGuard>,
}

pub struct JobHandle {
    inner: Mutex<JobInner>,
    done: Notify,
}

#[derive(Clone)]
pub struct JobManager {
    jobs: Arc<RwLock<HashMap<String, Arc<JobHandle>>>>,
    log_tx: Option<broadcast::Sender<(String, JobOutputLine)>>,
}

impl JobManager {
    pub fn new(log_tx: Option<broadcast::Sender<(String, JobOutputLine)>>) -> Self {
        Self {
            jobs: Arc::new(RwLock::new(HashMap::new())),
            log_tx,
        }
    }

    pub async fn spawn_and_wait(&self, cmd_str: &str, cwd: &Path, timeout_sec: u64) -> Result<Value> {
        let job_id = format!("job_{}", &Uuid::new_v4().simple().to_string()[..12]);
        // Clamp synchronous wait so MCP HTTP requests return cleanly before client deadlines.
        let sync_wait_sec = timeout_sec.clamp(1, 20);

        #[cfg(windows)]
        let mut cmd = {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            let mut c = Command::new("powershell");
            c.args([
                "-NoProfile",
                "-Command",
                &format!("[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; {}", cmd_str),
            ]);
            c.creation_flags(CREATE_NO_WINDOW);
            c
        };

        #[cfg(unix)]
        let mut cmd = {
            let mut c = Command::new("sh");
            c.args(["-c", cmd_str]);
            c.process_group(0);
            c
        };

        cmd.current_dir(cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let mut child = cmd.spawn().context("Failed to spawn child process")?;
        let guard = attach_process_tree(&child)?;

        let stdout = child.stdout.take().context("Missing stdout")?;
        let stderr = child.stderr.take().context("Missing stderr")?;

        let handle = Arc::new(JobHandle {
            inner: Mutex::new(JobInner {
                id: job_id.clone(),
                command: cmd_str.to_string(),
                status: JobStatus::Running,
                exit_code: None,
                next_seq: 1,
                logs: VecDeque::with_capacity(256),
                guard: Some(guard),
            }),
            done: Notify::new(),
        });

        self.jobs.write().await.insert(job_id.clone(), handle.clone());

        spawn_log_reader(handle.clone(), stdout, "stdout", self.log_tx.clone());
        spawn_log_reader(handle.clone(), stderr, "stderr", self.log_tx.clone());

        let wait_handle = handle.clone();
        let watchdog_log_tx = self.log_tx.clone();
        tokio::spawn(async move {
            let wait_res = tokio::time::timeout(
                Duration::from_secs(DEFAULT_MAX_JOB_RUNTIME_SEC),
                child.wait(),
            )
            .await;

            let mut inner = wait_handle.inner.lock().await;
            match wait_res {
                Ok(status_res) => {
                    if inner.status == JobStatus::Running {
                        inner.status = JobStatus::Exited;
                        inner.exit_code = status_res.ok().and_then(|s| s.code());
                    }
                }
                Err(_) => {
                    if inner.status == JobStatus::Running {
                        inner.status = JobStatus::TimedOut;
                        let entry = JobOutputLine {
                            seq: inner.next_seq,
                            stream: "system".to_string(),
                            text: format!(
                                "Watchdog terminated process tree after exceeding max runtime ({}s).",
                                DEFAULT_MAX_JOB_RUNTIME_SEC
                            ),
                        };
                        inner.next_seq += 1;
                        if inner.logs.len() >= MAX_LOG_LINES {
                            inner.logs.pop_front();
                        }
                        inner.logs.push_back(entry.clone());
                        let jid = inner.id.clone();
                        if let Some(tx) = &watchdog_log_tx {
                            let _ = tx.send((jid, entry));
                        }
                    }
                }
            }
            // Dropping ProcessTreeGuard terminates any lingering child processes on Windows/Unix.
            inner.guard.take();
            wait_handle.done.notify_waiters();
        });

        let _ = tokio::time::timeout(Duration::from_secs(sync_wait_sec), handle.done.notified()).await;
        self.poll(&job_id, 0).await
    }

    pub async fn poll(&self, job_id: &str, after_seq: u64) -> Result<Value> {
        let handle = self
            .jobs
            .read()
            .await
            .get(job_id)
            .cloned()
            .with_context(|| format!("Job not found: {}", job_id))?;

        let inner = handle.inner.lock().await;
        let lines: Vec<&JobOutputLine> = inner.logs.iter().filter(|l| l.seq > after_seq).collect();
        let last_seq = lines.last().map(|l| l.seq).unwrap_or(after_seq);

        let mut payload = json!({
            "job_id": inner.id,
            "command": inner.command,
            "status": inner.status,
            "exit_code": inner.exit_code,
            "last_seq": last_seq,
            "output": lines.iter().map(|l| format!("[{}] {}", l.stream, l.text)).collect::<Vec<_>>().join("\n")
        });

        if inner.status == JobStatus::Running {
            payload["hint"] = json!(format!(
                "Command is still running in background (watchdog limit: {}s). Call job_poll(job_id='{}', after_seq={}) to read more output, or job_kill to stop it.",
                DEFAULT_MAX_JOB_RUNTIME_SEC, inner.id, last_seq
            ));
        }

        Ok(payload)
    }

    pub async fn list_jobs(&self) -> Value {
        let handles: Vec<Arc<JobHandle>> = self.jobs.read().await.values().cloned().collect();
        let mut items = Vec::with_capacity(handles.len());
        for h in handles {
            let inner = h.inner.lock().await;
            items.push(json!({
                "job_id": inner.id,
                "command": inner.command,
                "status": inner.status,
                "exit_code": inner.exit_code,
                "log_lines": inner.logs.len(),
            }));
        }
        json!(items)
    }

    pub async fn kill(&self, job_id: &str) -> Result<Value> {
        let handle = self
            .jobs
            .read()
            .await
            .get(job_id)
            .cloned()
            .with_context(|| format!("Job not found: {}", job_id))?;

        let mut inner = handle.inner.lock().await;
        if inner.status == JobStatus::Running {
            inner.status = JobStatus::Killed;
            inner.guard.take();
            handle.done.notify_waiters();
        }
        Ok(json!({ "job_id": job_id, "status": "killed" }))
    }

    /// Terminate every currently running background job and its process tree (used by Hub emergency stop).
    pub async fn kill_all(&self) -> usize {
        let handles: Vec<Arc<JobHandle>> = self.jobs.read().await.values().cloned().collect();
        let mut killed = 0usize;
        for handle in handles {
            let mut inner = handle.inner.lock().await;
            if inner.status == JobStatus::Running {
                inner.status = JobStatus::Killed;
                inner.guard.take();
                handle.done.notify_waiters();
                killed += 1;
            }
        }
        killed
    }
}

fn spawn_log_reader<R: tokio::io::AsyncRead + Unpin + Send + 'static>(
    handle: Arc<JobHandle>,
    reader: R,
    stream: &'static str,
    log_tx: Option<broadcast::Sender<(String, JobOutputLine)>>,
) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let mut inner = handle.inner.lock().await;
            let entry = JobOutputLine {
                seq: inner.next_seq,
                stream: stream.to_string(),
                text: line,
            };
            inner.next_seq += 1;
            if inner.logs.len() >= MAX_LOG_LINES {
                inner.logs.pop_front();
            }
            inner.logs.push_back(entry.clone());
            let job_id = inner.id.clone();
            drop(inner);

            if let Some(tx) = &log_tx {
                let _ = tx.send((job_id, entry));
            }
        }
    });
}

#[cfg(windows)]
fn attach_process_tree(child: &tokio::process::Child) -> Result<ProcessTreeGuard> {
    use std::mem::size_of;
    use windows_sys::Win32::System::JobObjects::*;

    let raw_handle = child.raw_handle().context("Missing Windows process handle")?;
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            bail!("CreateJobObjectW failed");
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if ok == 0 {
            windows_sys::Win32::Foundation::CloseHandle(job);
            bail!("SetInformationJobObject failed");
        }
        if AssignProcessToJobObject(job, raw_handle as _) == 0 {
            windows_sys::Win32::Foundation::CloseHandle(job);
            bail!("AssignProcessToJobObject failed");
        }
        Ok(ProcessTreeGuard { job_handle: job })
    }
}

#[cfg(unix)]
fn attach_process_tree(child: &tokio::process::Child) -> Result<ProcessTreeGuard> {
    let pid = child.id().context("Missing Unix PID")? as i32;
    Ok(ProcessTreeGuard { pgid: pid })
}

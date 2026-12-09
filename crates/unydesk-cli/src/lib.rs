use chrono::{DateTime, Utc};
use dashmap::DashMap;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::os::windows::process::CommandExt;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::oneshot;
use unydesk_core::{AppContext, ErrorCode, Severity, UnyError, UnyResult};

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredCli {
    pub name: String,
    pub path: String,
    pub available: bool,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CliStatus {
    Running,
    Completed,
    Failed,
    TimedOut,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliSessionRecord {
    pub session_id: String,
    pub shell: String,
    pub command: String,
    pub working_dir: String,
    pub status: CliStatus,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub duration_ms: u64,
}

struct RunningHandle {
    cancel_tx: Option<oneshot::Sender<()>>,
}

pub struct CliManager {
    ctx: Arc<AppContext>,
    sessions: Arc<DashMap<String, CliSessionRecord>>,
    history_order: Mutex<VecDeque<String>>,
    running: DashMap<String, RunningHandle>,
}

impl CliManager {
    pub fn new(ctx: Arc<AppContext>) -> Self {
        Self {
            ctx,
            sessions: Arc::new(DashMap::new()),
            history_order: Mutex::new(VecDeque::with_capacity(200)),
            running: DashMap::new(),
        }
    }

    pub fn discover_clis(&self) -> Vec<DiscoveredCli> {
        let candidates = [
            ("powershell", "powershell.exe", "-NoProfile -Command $PSVersionTable.PSVersion.ToString()"),
            ("pwsh", "pwsh.exe", "--version"),
            ("cmd", "cmd.exe", "/c ver"),
            ("git", "git.exe", "--version"),
            ("python", "python.exe", "--version"),
            ("node", "node.exe", "--version"),
            ("cargo", "cargo.exe", "--version"),
            ("rustc", "rustc.exe", "--version"),
            ("docker", "docker.exe", "--version"),
            ("wsl", "wsl.exe", "--status"),
            ("ffmpeg", "ffmpeg.exe", "-version"),
        ];

        candidates
            .iter()
            .map(|(name, bin, ver_arg)| {
                let path = which_in_path(bin);
                let version = path.as_ref().and_then(|p| {
                    let args: Vec<&str> = ver_arg.split_whitespace().collect();
                    let out = std::process::Command::new(p)
                        .args(&args)
                        .creation_flags(CREATE_NO_WINDOW)
                        .output()
                        .ok()?;
                    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if text.is_empty() {
                        None
                    } else {
                        Some(text.lines().next().unwrap_or("").to_string())
                    }
                });
                DiscoveredCli {
                    name: name.to_string(),
                    path: path.clone().unwrap_or_default(),
                    available: path.is_some(),
                    version,
                }
            })
            .collect()
    }

    pub async fn run_command(
        &self,
        shell: &str,
        command: &str,
        working_dir: Option<&str>,
        timeout_secs: Option<u64>,
        env_overrides: Option<HashMap<String, String>>,
    ) -> UnyResult<CliSessionRecord> {
        self.run_with_id(uuid::Uuid::new_v4().to_string(), shell, command, working_dir, timeout_secs, env_overrides, None).await
    }

    pub async fn start_command(self: &Arc<Self>, shell: String, command: String, working_dir: Option<String>, timeout_secs: Option<u64>) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        let task_id = id.clone();
        let manager = Arc::clone(self);
        let (ready_tx, ready_rx) = oneshot::channel();
        tokio::spawn(async move {
            let _ = manager.run_with_id(task_id, &shell, &command, working_dir.as_deref(), timeout_secs, None, Some(ready_tx)).await;
        });
        let _ = ready_rx.await;
        id
    }

    pub fn session(&self, id: &str) -> Option<CliSessionRecord> {
        self.sessions.get(id).map(|r| r.clone())
    }

    async fn run_with_id(&self, session_id: String, shell: &str, command: &str, working_dir: Option<&str>, timeout_secs: Option<u64>, env_overrides: Option<HashMap<String, String>>, ready: Option<oneshot::Sender<()>>) -> UnyResult<CliSessionRecord> {
        let cwd = working_dir
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                self.ctx
                    .config
                    .lock()
                    .workspace_dirs
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "C:\\".to_string())
            });

        let timeout = timeout_secs.unwrap_or_else(|| self.ctx.config.lock().command_timeout_secs);
        let started_at = Utc::now();

        let record = CliSessionRecord {
            session_id: session_id.clone(),
            shell: shell.to_string(),
            command: self.ctx.secrets.redact_text(command),
            working_dir: cwd.clone(),
            status: CliStatus::Running,
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            started_at,
            finished_at: None,
            duration_ms: 0,
        };
        self.sessions.insert(session_id.clone(), record);
        {
            let mut order = self.history_order.lock();
            if order.len() >= 200 {
                if let Some(old_id) = order.pop_front() {
                    if !self.running.contains_key(&old_id) { self.sessions.remove(&old_id); }
                }
            }
            order.push_back(session_id.clone());
        }

        let (prog, args): (&str, Vec<&str>) = match shell.to_lowercase().as_str() {
            "cmd" => ("cmd.exe", vec!["/C", command]),
            "pwsh" => ("pwsh.exe", vec!["-NoProfile", "-NonInteractive", "-Command", command]),
            _ => (
                "powershell.exe",
                vec!["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", command],
            ),
        };

        let mut cmd = Command::new(prog);
        cmd.args(&args)
            .current_dir(&cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);

        if let Some(envs) = env_overrides {
            for (k, v) in envs {
                cmd.env(k, v);
            }
        }

        let mut child = cmd.spawn().map_err(|e| {
            let err = UnyError::new(
                ErrorCode::CliSpawnFailed,
                Severity::Error,
                "Failed to spawn CLI process",
                e.to_string(),
                "Shell executable missing or working directory invalid",
                "Verify shell and working directory exist",
                false,
            );
            if let Some(mut rec) = self.sessions.get_mut(&session_id) {
                rec.status = CliStatus::Failed;
                rec.stderr = err.to_string();
                rec.finished_at = Some(Utc::now());
            }
            err
        })?;

        if let Some(pid) = child.id() {
            let _ = self.ctx.jobs.assign_pid(pid);
        }

        let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
        self.running.insert(
            session_id.clone(),
            RunningHandle {
                cancel_tx: Some(cancel_tx),
            },
        );

        if let Some(tx) = ready { let _ = tx.send(()); }
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();

        let sid_out = session_id.clone();
        let sessions_out = Arc::clone(&self.sessions);
        let secrets_out = self.ctx.secrets.clone();
        let mut out_task = tokio::spawn(async move {
            if let Some(pipe) = stdout_pipe {
                let mut reader = BufReader::new(pipe).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let clean = secrets_out.redact_text(&line);
                    if let Some(mut rec) = sessions_out.get_mut(&sid_out) {
                        if rec.stdout.len() < 512_000 {
                            rec.stdout.push_str(&clean);
                            rec.stdout.push('\n');
                        }
                    }
                }
            }
        });

        let sid_err = session_id.clone();
        let sessions_err = Arc::clone(&self.sessions);
        let secrets_err = self.ctx.secrets.clone();
        let mut err_task = tokio::spawn(async move {
            if let Some(pipe) = stderr_pipe {
                let mut reader = BufReader::new(pipe).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let clean = secrets_err.redact_text(&line);
                    if let Some(mut rec) = sessions_err.get_mut(&sid_err) {
                        if rec.stderr.len() < 512_000 {
                            rec.stderr.push_str(&clean);
                            rec.stderr.push('\n');
                        }
                    }
                }
            }
        });

        let wait_fut = child.wait();
        let final_status: (CliStatus, Option<i32>);

        tokio::select! {
            res = wait_fut => {
                match res {
                    Ok(st) => {
                        let code = st.code();
                        final_status = (
                            if st.success() { CliStatus::Completed } else { CliStatus::Failed },
                            code
                        );
                    }
                    Err(_) => {
                        final_status = (CliStatus::Failed, None);
                    }
                }
            }
            _ = tokio::time::sleep(std::time::Duration::from_secs(timeout)) => {
                let _ = child.kill().await;
                final_status = (CliStatus::TimedOut, None);
            }
            _ = &mut cancel_rx => {
                let _ = child.kill().await;
                final_status = (CliStatus::Cancelled, None);
            }
        }

        if tokio::time::timeout(std::time::Duration::from_secs(3), &mut out_task).await.is_err() { out_task.abort(); }
        if tokio::time::timeout(std::time::Duration::from_secs(3), &mut err_task).await.is_err() { err_task.abort(); }
        self.running.remove(&session_id);

        let finished_at = Utc::now();
        let duration_ms = (finished_at - started_at).num_milliseconds().max(0) as u64;

        if let Some(mut rec) = self.sessions.get_mut(&session_id) {
            rec.status = final_status.0;
            rec.exit_code = final_status.1;
            rec.finished_at = Some(finished_at);
            rec.duration_ms = duration_ms;
        }

        self.ctx.log(
            "info",
            "CLI",
            format!("Executed {} ({:?}, {}ms)", shell, final_status.0, duration_ms),
            Some(self.ctx.secrets.redact_text(command)),
        );

        let result = self.sessions.get(&session_id).map(|r| r.clone()).unwrap();
        if result.status == CliStatus::TimedOut {
            return Err(UnyError::new(
                ErrorCode::CliTimeout,
                Severity::Warning,
                "CLI command timed out",
                format!("Exceeded {timeout}s"),
                "Command hung or took longer than configured timeout",
                "Increase timeout or run as background process",
                true,
            ));
        }
        Ok(result)
    }

    pub fn cancel_session(&self, session_id: &str) -> UnyResult<()> {
        if let Some(mut handle) = self.running.get_mut(session_id) {
            if let Some(tx) = handle.cancel_tx.take() {
                let _ = tx.send(());
                return Ok(());
            }
        }
        Err(UnyError::new(
            ErrorCode::CliSessionNotFound,
            Severity::Warning,
            "CLI session not running",
            format!("session_id={session_id}"),
            "Session already finished or invalid ID",
            "Refresh CLI history",
            false,
        ))
    }

    pub fn list_history(&self) -> Vec<CliSessionRecord> {
        let order = self.history_order.lock();
        order
            .iter()
            .rev()
            .filter_map(|id| self.sessions.get(id).map(|r| r.clone()))
            .collect()
    }
}

fn which_in_path(bin: &str) -> Option<String> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().to_string());
        }
    }
    None
}

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use unydesk_cli::{CliManager, CliStatus};
use unydesk_core::{ErrorCode, Severity, UnyError, UnyResult};

#[derive(Clone, Serialize)]
pub struct AgentTask {
    pub task_id: String,
    pub agent: String,
    pub title: String,
    pub mode: String,
    pub status: String,
    pub summary: String,
    pub created_at: String,
    pub finished_at: Option<String>,
    #[serde(skip)]
    owner: String,
}
struct State {
    records: Vec<AgentTask>,
    queue: VecDeque<String>,
    commands: HashMap<String, (String, Option<String>)>,
    notices: VecDeque<AgentTask>,
}
pub struct TaskCoordinator {
    state: Mutex<State>,
    pub gate: tokio::sync::RwLock<()>,
}
impl Default for TaskCoordinator {
    fn default() -> Self {
        Self { state: Mutex::new(State { records: Vec::new(), queue: VecDeque::new(), commands: HashMap::new(), notices: VecDeque::new() }), gate: tokio::sync::RwLock::new(()) }
    }
}
fn error(message: &str) -> UnyError {
    UnyError::new(ErrorCode::McpInvalidParams, Severity::Warning, message, message, "Task conflict, invalid task, or ownership mismatch", "Use task_begin, task_status and task_finish with your own task ID", true)
}
fn running(cli: &CliManager, id: &str) -> bool {
    cli.session(id).map_or(false, |s| s.status == CliStatus::Running)
}
impl State {
    fn legacy_busy(&self, cli: &CliManager) -> bool {
        self.commands.iter().any(|(id, (_, task))| task.is_none() && running(cli, id))
    }
    fn refresh(&mut self, cli: &CliManager) {
        if self.legacy_busy(cli) || self.records.iter().any(|t| t.status == "running" && t.mode == "write") { return; }
        loop {
            let Some(id) = self.queue.front().cloned() else { break; };
            let Some(i) = self.records.iter().position(|t| t.task_id == id && t.status == "queued") else { self.queue.pop_front(); continue; };
            if self.records[i].mode == "write" && self.records.iter().any(|t| t.status == "running") { break; }
            let write = self.records[i].mode == "write";
            self.records[i].status = "running".into();
            self.queue.pop_front();
            if write { break; }
        }
    }
}
impl TaskCoordinator {
    pub fn begin(&self, cli: &CliManager, owner: &str, agent: &str, title: &str, mode: &str) -> UnyResult<AgentTask> {
        if !matches!(mode,"read"|"write") || title.trim().is_empty() || title.chars().count() > 160 { return Err(error("Invalid task title or mode")); }
        let mut s = self.state.lock();
        if s.records.iter().filter(|t| matches!(t.status.as_str(),"queued"|"running")).count() >= 64 { return Err(error("Task queue full")); }
        while s.records.len() >= 256 {
            let Some(i) = s.records.iter().position(|t| !matches!(t.status.as_str(),"queued"|"running")) else { return Err(error("Task history full")); };
            s.records.remove(i);
        }
        let id = uuid::Uuid::new_v4().to_string();
        s.records.push(AgentTask { task_id: id.clone(), agent: agent.chars().take(100).collect(), title: title.to_string(), mode: mode.to_string(), status: "queued".into(), summary: String::new(), created_at: chrono::Utc::now().to_rfc3339(), finished_at: None, owner: owner.to_string() });
        s.queue.push_back(id.clone());
        s.refresh(cli);
        Ok(s.records.iter().find(|t| t.task_id == id).unwrap().clone())
    }
    pub fn status(&self, cli: &CliManager, owner: &str, id: &str) -> UnyResult<AgentTask> {
        let mut s = self.state.lock();
        s.refresh(cli);
        s.records.iter().find(|t| t.task_id == id && t.owner == owner).cloned().ok_or_else(|| error("Unknown task or task belongs to another agent"))
    }
    pub fn authorize(&self, cli: &CliManager, owner: &str, id: Option<&str>, read: bool, diagnostic: bool, name: &str) -> UnyResult<()> {
        let mut s = self.state.lock();
        s.refresh(cli);
        if diagnostic { return Ok(()); }
        if let Some(id) = id {
            let t = s.records.iter().find(|t| t.task_id == id && t.owner == owner).ok_or_else(|| error("Task not owned by this agent"))?;
            if t.status != "running" { return Err(error("Task is not running; check task_status")); }
            if !read && t.mode != "write" { return Err(error("Read-only task cannot modify computer resources")); }
            return Ok(());
        }
        if s.records.iter().any(|t| matches!(t.status.as_str(),"running"|"queued")) && !(s.legacy_busy(cli) && matches!(name,"cli_cancel"|"cli_status"|"cli_history")) { return Err(error("Computer is reserved by an agent task; begin a task and wait for its turn")); }
        if s.legacy_busy(cli) && !matches!(name,"cli_cancel"|"cli_status"|"cli_history") { return Err(error("A background CLI command is still running")); }
        Ok(())
    }
    pub fn record_command(&self, owner: &str, task: Option<&str>, id: &str) {
        let mut s = self.state.lock();
        s.commands.insert(id.to_string(),(owner.to_string(),task.map(str::to_owned)));
    }
    pub fn command_allowed(&self, owner: &str, task: Option<&str>, id: &str) -> bool {
        self.state.lock().commands.get(id).map_or(false, |(o,t)| o == owner && t.as_deref() == task)
    }
    pub fn finish(&self, cli: &CliManager, owner: Option<&str>, id: &str, status: &str, summary: &str) -> UnyResult<AgentTask> {
        if !matches!(status,"completed"|"failed"|"cancelled") || summary.chars().count() > 500 { return Err(error("Invalid completion status or summary")); }
        let mut s = self.state.lock();
        let i = s.records.iter().position(|t| t.task_id == id && owner.map_or(true, |o| t.owner == o)).ok_or_else(|| error("Unknown task or wrong owner"))?;
        if s.records[i].status != "running" && !(s.records[i].status == "queued" && status == "cancelled") { return Err(error("Task cannot be finished in its current state")); }
        if s.commands.iter().any(|(cid,(_,tid))| tid.as_deref() == Some(id) && running(cli,cid)) { return Err(error("Task still has a running CLI command; cancel it or wait for completion")); }
        s.records[i].status = status.into();
        s.records[i].summary = summary.to_string();
        s.records[i].finished_at = Some(chrono::Utc::now().to_rfc3339());
        let t = s.records[i].clone();
        s.queue.retain(|x| x != id);
        s.notices.push_back(t.clone());
        s.refresh(cli);
        Ok(t)
    }
    pub fn all(&self, cli: &CliManager) -> Vec<AgentTask> {
        let mut s = self.state.lock(); s.refresh(cli); s.records.clone()
    }
    pub fn has_active_owner(&self, owner: &str) -> bool {
        self.state.lock().records.iter().any(|t| t.owner == owner && matches!(t.status.as_str(), "queued"|"running"))
    }
    pub fn notices(&self) -> Vec<AgentTask> { self.state.lock().notices.drain(..).collect() }
}
pub fn text_task(value: impl Serialize) -> UnyResult<Value> {
    Ok(json!({"content":[{"type":"text","text":serde_json::to_string_pretty(&value).unwrap_or_default()}]}))
}

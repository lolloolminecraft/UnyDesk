pub mod autostart;
pub mod config;
pub mod error;
pub mod job;
pub mod paths;
pub mod secrets;
pub mod telemetry;

pub use autostart::{is_windows_autostart_enabled, sync_windows_autostart};
pub use config::{AppConfig, Language, Theme, TunnelConfig};
pub use error::{ErrorCode, Severity, UnyError, UnyResult};
pub use job::JobGuard;
pub use paths::AppPaths;
pub use secrets::SecretStore;
pub use telemetry::{LogEntry, LogRing, SystemMetrics, TelemetryCollector};

use parking_lot::Mutex;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentRunState {
    Running,
    Paused,
    Stopped,
}

pub struct AppContext {
    pub paths: AppPaths,
    pub config: Mutex<AppConfig>,
    pub secrets: Arc<SecretStore>,
    pub jobs: Arc<JobGuard>,
    pub logs: Mutex<LogRing>,
    pub telemetry: TelemetryCollector,
    pub agent_state: Mutex<AgentRunState>,
    pub active_task: Mutex<Option<String>>,
}

impl AppContext {
    pub fn init(force_portable: bool) -> UnyResult<Arc<Self>> {
        let paths = AppPaths::detect(force_portable);
        let config = AppConfig::load(&paths.config_file)?;
        let secrets = Arc::new(SecretStore::open(&paths.secrets_file)?);
        let jobs = Arc::new(JobGuard::new()?);
        let max_logs = config.max_log_entries;
        let ctx = Arc::new(Self {
            paths,
            config: Mutex::new(config),
            secrets,
            jobs,
            logs: Mutex::new(LogRing::new(max_logs)),
            telemetry: TelemetryCollector::new(),
            agent_state: Mutex::new(AgentRunState::Running),
            active_task: Mutex::new(None),
        });
        ctx.log("info", "CORE", "UnyDesk core initialized", None);
        Ok(ctx)
    }

    pub fn log(&self, level: &str, category: &str, message: impl Into<String>, details: Option<String>) {
        let msg = self.secrets.redact_text(&message.into());
        let det = details.map(|d| self.secrets.redact_text(&d));
        self.logs.lock().push(level, category, msg, det);
    }
}

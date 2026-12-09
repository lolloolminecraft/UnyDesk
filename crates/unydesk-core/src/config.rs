use crate::error::{ErrorCode, Severity, UnyError, UnyResult};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Ru,
    En,
}

impl Default for Language {
    fn default() -> Self {
        Self::Ru
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
}

impl Default for Theme {
    fn default() -> Self {
        Self::Dark
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TunnelConfig {
    pub enabled: bool,
    pub tunnel_id: String,
    pub hostname: String,
    pub local_mcp_port: u16,
}

impl Default for TunnelConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            tunnel_id: String::new(),
            hostname: String::new(),
            local_mcp_port: 37420,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub config_version: u32,
    pub language: Language,
    pub theme: Theme,
    pub autostart: bool,
    pub auto_start_mcp: bool,
    pub auto_start_tunnel: bool,
    pub minimize_to_tray: bool,
    pub workspace_dirs: Vec<String>,
    pub capture_fps: u8,
    pub image_quality: u8,
    pub command_timeout_secs: u64,
    pub log_level: String,
    pub max_log_entries: usize,
    pub system_audio_capture_enabled: bool,
    pub main_space_mode_allowed: bool,
    pub tunnel: TunnelConfig,
    pub update_channel: String,
    pub auto_check_updates: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        let user_profile = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users".to_string());
        Self {
            config_version: 2,
            language: Language::Ru,
            theme: Theme::Dark,
            autostart: false,
            auto_start_mcp: true,
            auto_start_tunnel: true,
            minimize_to_tray: true,
            workspace_dirs: vec![user_profile],
            capture_fps: 2,
            image_quality: 80,
            command_timeout_secs: 60,
            log_level: "info".to_string(),
            max_log_entries: 2000,
            system_audio_capture_enabled: false,
            main_space_mode_allowed: false,
            tunnel: TunnelConfig::default(),
            update_channel: "https://api.github.com/repos/lolloolminecraft/UnyDesk/releases".to_string(),
            auto_check_updates: true,
        }
    }
}

impl AppConfig {
    pub fn load(path: &Path) -> UnyResult<Self> {
        if !path.exists() {
            let cfg = Self::default();
            cfg.save(path)?;
            return Ok(cfg);
        }
        let raw = std::fs::read_to_string(path).map_err(|e| {
            UnyError::new(
                ErrorCode::CoreConfigLoadFailed,
                Severity::Error,
                "Failed to read configuration file",
                e.to_string(),
                "Config file is unreadable or locked",
                "Check permissions on the UnyDesk data directory",
                true,
            )
        })?;
        let mut cfg: Self = serde_json::from_str(&raw).map_err(|e| {
            UnyError::new(
                ErrorCode::CoreConfigLoadFailed,
                Severity::Error,
                "Failed to parse configuration JSON",
                e.to_string(),
                "Config file is corrupted or manually edited with invalid JSON",
                "Restore config.json from backup or delete it to regenerate defaults",
                false,
            )
        })?;

        // Seamless migration from v1.0.0 config (config_version < 2)
        if cfg.config_version < 2 || serde_json::from_str::<serde_json::Value>(&raw).ok().and_then(|v| v.get("config_version").and_then(|n| n.as_u64())).unwrap_or(1) < 2 {
            let bak = path.with_extension("json.v1.bak");
            if !bak.exists() {
                std::fs::copy(path, &bak).map_err(|e| UnyError::new(ErrorCode::CoreConfigLoadFailed, Severity::Error, "Cannot back up legacy configuration", e.to_string(), "Backup failed", "Check data directory permissions", true))?;
            }
            cfg.config_version = 2;
            cfg.save(path)?;
        }

        if cfg.update_channel == "https://api.github.com/repos/unydesk/unydesk/releases" {
            cfg.update_channel = Self::default().update_channel;
            cfg.save(path)?;
        }
        Ok(cfg)
    }

    pub fn save(&self, path: &Path) -> UnyResult<()> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| {
            UnyError::new(
                ErrorCode::CoreConfigSaveFailed,
                Severity::Error,
                "Failed to serialize configuration",
                e.to_string(),
                "Internal serialization error",
                "Report this issue with technical details",
                false,
            )
        })?;
        std::fs::write(path, json).map_err(|e| {
            UnyError::new(
                ErrorCode::CoreConfigSaveFailed,
                Severity::Error,
                "Failed to write configuration file",
                e.to_string(),
                "Disk full or permission denied",
                "Ensure write access to the UnyDesk data directory",
                true,
            )
        })
    }
}

use futures_util::StreamExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use unydesk_core::{AppContext, ErrorCode, Severity, UnyError, UnyResult};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const KEY_CF_TOKEN: &str = "cf.tunnel_token";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TunnelState {
    Stopped,
    Downloading,
    Starting,
    Connected,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunnelStatus {
    pub state: TunnelState,
    pub binary_present: bool,
    pub binary_path: Option<String>,
    pub has_token: bool,
    pub hostname: String,
    pub tunnel_id: String,
    pub mcp_url: Option<String>,
    pub last_error: Option<String>,
    pub owned_pid: Option<u32>,
}

pub struct TunnelManager {
    ctx: Arc<AppContext>,
    state: Mutex<TunnelState>,
    child: Mutex<Option<Child>>,
    last_error: Mutex<Option<String>>,
    http: reqwest::Client,
}

impl TunnelManager {
    pub fn new(ctx: Arc<AppContext>) -> Self {
        Self {
            ctx,
            state: Mutex::new(TunnelState::Stopped),
            child: Mutex::new(None),
            last_error: Mutex::new(None),
            http: reqwest::Client::builder()
                .user_agent("UnyDesk/1.0")
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .unwrap(),
        }
    }

    pub fn find_binary(&self) -> Option<PathBuf> {
        let local = self.ctx.paths.bin_dir.join("cloudflared.exe");
        if local.is_file() {
            return Some(local);
        }
        if let Some(paths) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&paths) {
                let cand = dir.join("cloudflared.exe");
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
        None
    }

    pub fn save_tunnel_credentials(
        &self,
        tunnel_id: &str,
        hostname: &str,
        token: Option<&str>,
    ) -> UnyResult<()> {
        {
            let mut cfg = self.ctx.config.lock();
            cfg.tunnel.tunnel_id = tunnel_id.trim().to_string();
            cfg.tunnel.hostname = hostname
                .trim()
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/')
                .to_string();
            cfg.save(&self.ctx.paths.config_file)?;
        }
        if let Some(tok) = token {
            let trimmed = tok.trim();
            if !trimmed.is_empty() {
                self.ctx.secrets.set(KEY_CF_TOKEN, trimmed)?;
            }
        }
        self.ctx
            .log("info", "CF", "Saved Cloudflare Tunnel configuration", None);
        Ok(())
    }

    pub async fn ensure_binary(&self) -> UnyResult<PathBuf> {
        if let Some(p) = self.find_binary() {
            return Ok(p);
        }
        self.download_official_cloudflared().await
    }

    pub async fn download_official_cloudflared(&self) -> UnyResult<PathBuf> {
        *self.state.lock() = TunnelState::Downloading;
        self.ctx
            .log("info", "CF", "Downloading official cloudflared from GitHub Releases", None);

        // Query latest release metadata to obtain official binary URL & SHA256 if published
        let rel: serde_json::Value = self
            .http
            .get("https://api.github.com/repos/cloudflare/cloudflared/releases/latest")
            .send()
            .await
            .map_err(|e| {
                *self.state.lock() = TunnelState::Error;
                UnyError::new(
                    ErrorCode::CfDownloadFailed,
                    Severity::Error,
                    "Failed to query Cloudflare GitHub release",
                    e.to_string(),
                    "Network error or GitHub API unreachable",
                    "Check internet connection and retry",
                    true,
                )
            })?
            .json()
            .await
            .map_err(|e| {
                *self.state.lock() = TunnelState::Error;
                UnyError::new(
                    ErrorCode::CfDownloadFailed,
                    Severity::Error,
                    "Invalid GitHub release JSON for cloudflared",
                    e.to_string(),
                    "Unexpected response format",
                    "Retry",
                    true,
                )
            })?;

        let expected_sha256 = extract_sha256_from_release_body(rel["body"].as_str().unwrap_or(""));

        let asset_url = rel["assets"]
            .as_array()
            .and_then(|arr| {
                arr.iter().find(|a| {
                    a["name"].as_str() == Some("cloudflared-windows-amd64.exe")
                })
            })
            .and_then(|a| a["browser_download_url"].as_str())
            .unwrap_or("https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-windows-amd64.exe")
            .to_string();

        let resp = self.http.get(&asset_url).send().await.map_err(|e| {
            *self.state.lock() = TunnelState::Error;
            UnyError::new(
                ErrorCode::CfDownloadFailed,
                Severity::Error,
                "Failed to download cloudflared-windows-amd64.exe",
                e.to_string(),
                "Download interrupted",
                "Retry download",
                true,
            )
        })?;

        if !resp.status().is_success() {
            *self.state.lock() = TunnelState::Error;
            return Err(UnyError::new(
                ErrorCode::CfDownloadFailed,
                Severity::Error,
                "cloudflared download returned HTTP error",
                format!("HTTP {}", resp.status()),
                "GitHub CDN error",
                "Retry download",
                true,
            ));
        }

        let tmp_path = self.ctx.paths.temp_dir.join("cloudflared-download.exe");
        let mut file = tokio::fs::File::create(&tmp_path).await.map_err(|e| {
            UnyError::new(
                ErrorCode::FsIoError,
                Severity::Error,
                "Failed to create temp file for cloudflared",
                e.to_string(),
                "Disk error",
                "Check temp dir permissions",
                true,
            )
        })?;

        let mut hasher = Sha256::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let data = chunk.map_err(|e| {
                UnyError::new(
                    ErrorCode::CfDownloadFailed,
                    Severity::Error,
                    "Stream error while downloading cloudflared",
                    e.to_string(),
                    "Connection reset",
                    "Retry",
                    true,
                )
            })?;
            hasher.update(&data);
            tokio::io::AsyncWriteExt::write_all(&mut file, &data)
                .await
                .map_err(|e| {
                    UnyError::new(
                        ErrorCode::FsIoError,
                        Severity::Error,
                        "Write error while saving cloudflared",
                        e.to_string(),
                        "Disk full",
                        "Free disk space",
                        true,
                    )
                })?;
        }

        let actual_sha = hex::encode(hasher.finalize());
        if let Some(expected) = expected_sha256 {
            if !actual_sha.eq_ignore_ascii_case(&expected) {
                let _ = tokio::fs::remove_file(&tmp_path).await;
                *self.state.lock() = TunnelState::Error;
                return Err(UnyError::new(
                    ErrorCode::CfChecksumMismatch,
                    Severity::Critical,
                    "cloudflared SHA-256 checksum mismatch",
                    format!("expected={expected}, actual={actual_sha}"),
                    "Downloaded binary does not match official Cloudflare release checksum",
                    "Retry download or install official cloudflared manually",
                    false,
                ));
            }
        }

        let dest_path = self.ctx.paths.bin_dir.join("cloudflared.exe");
        tokio::fs::rename(&tmp_path, &dest_path).await.map_err(|e| {
            UnyError::new(
                ErrorCode::FsIoError,
                Severity::Error,
                "Failed to install cloudflared.exe into bin directory",
                e.to_string(),
                "File locked",
                "Close running cloudflared and retry",
                true,
            )
        })?;

        *self.state.lock() = TunnelState::Stopped;
        self.ctx.log(
            "info",
            "CF",
            format!("Verified and installed cloudflared (sha256: {})", &actual_sha[..12]),
            None,
        );
        Ok(dest_path)
    }

    pub async fn start(&self) -> UnyResult<()> {
        if self.child.lock().is_some() {
            return Ok(());
        }

        let bin = self.ensure_binary().await?;
        let token = self.ctx.secrets.get(KEY_CF_TOKEN).ok_or_else(|| {
            *self.state.lock() = TunnelState::Error;
            UnyError::new(
                ErrorCode::CfTokenMissing,
                Severity::Warning,
                "Cloudflare Tunnel Token is not configured",
                "Missing secret cf.tunnel_token",
                "User has not entered their Cloudflare Tunnel Token yet",
                "Enter your Cloudflare Tunnel Token and hostname in UnyDesk setup",
                false,
            )
        })?;

        *self.state.lock() = TunnelState::Starting;
        *self.last_error.lock() = None;

        // Pass token via TUNNEL_TOKEN env var so it is never exposed in process command line
        let child = Command::new(&bin)
            .args(["tunnel", "--no-autoupdate", "run"])
            .env("TUNNEL_TOKEN", &token)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| {
                *self.state.lock() = TunnelState::Error;
                UnyError::new(
                    ErrorCode::CfStartFailed,
                    Severity::Error,
                    "Failed to start cloudflared process",
                    e.to_string(),
                    "Executable blocked or missing",
                    "Verify cloudflared.exe in bin directory",
                    true,
                )
            })?;

        let pid = child.id();
        let _ = self.ctx.jobs.assign_pid(pid);
        *self.child.lock() = Some(child);
        *self.state.lock() = TunnelState::Connected;
        self.ctx
            .log("info", "CF", format!("Started owned cloudflared instance (pid={pid})"), None);
        Ok(())
    }

    pub fn stop(&self) {
        if let Some(mut child) = self.child.lock().take() {
            let pid = child.id();
            let _ = child.kill();
            let _ = child.wait();
            self.ctx
                .log("info", "CF", format!("Stopped owned cloudflared instance (pid={pid})"), None);
        }
        *self.state.lock() = TunnelState::Stopped;
    }

    pub async fn verify_endpoint(&self) -> UnyResult<bool> {
        let host = self.ctx.config.lock().tunnel.hostname.clone();
        if host.is_empty() {
            return Err(UnyError::new(
                ErrorCode::CfEndpointUnreachable,
                Severity::Warning,
                "Tunnel hostname not configured",
                "Empty hostname",
                "No public hostname set",
                "Configure your Cloudflare Tunnel hostname",
                false,
            ));
        }
        let url = format!("https://{host}/health");
        let resp = self.http.get(&url).send().await.map_err(|e| {
            UnyError::new(
                ErrorCode::CfEndpointUnreachable,
                Severity::Warning,
                "HTTPS MCP endpoint unreachable",
                e.to_string(),
                "Tunnel not yet propagated or DNS/route misconfigured",
                "Verify Cloudflare Zero Trust public hostname points to http://127.0.0.1:37420",
                true,
            )
        })?;
        Ok(resp.status().is_success())
    }

    pub fn status(&self) -> TunnelStatus {
        let bin = self.find_binary();
        let cfg = self.ctx.config.lock();
        let hostname = cfg.tunnel.hostname.clone();
        let tunnel_id = cfg.tunnel.tunnel_id.clone();
        drop(cfg);

        let mcp_url = if hostname.is_empty() {
            None
        } else {
            Some(format!("https://{hostname}/mcp"))
        };

        let owned_pid = self.child.lock().as_ref().map(|c| c.id());

        TunnelStatus {
            state: *self.state.lock(),
            binary_present: bin.is_some(),
            binary_path: bin.map(|p| p.to_string_lossy().to_string()),
            has_token: self.ctx.secrets.get(KEY_CF_TOKEN).is_some(),
            hostname,
            tunnel_id,
            mcp_url,
            last_error: self.last_error.lock().clone(),
            owned_pid,
        }
    }
}

fn extract_sha256_from_release_body(body: &str) -> Option<String> {
    for line in body.lines() {
        if line.contains("cloudflared-windows-amd64.exe") {
            for token in line.split_whitespace() {
                if token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) {
                    return Some(token.to_string());
                }
            }
        }
    }
    None
}

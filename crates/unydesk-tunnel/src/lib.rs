use futures_util::StreamExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader};
use std::net::ToSocketAddrs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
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
    Registering,
    Connected,
    Reconnecting,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunnelStatus {
    pub state: TunnelState,
    pub binary_present: bool,
    pub binary_path: Option<String>,
    pub binary_version: Option<String>,
    pub has_token: bool,
    pub hostname: String,
    pub tunnel_id: String,
    pub mcp_url: Option<String>,
    pub last_error: Option<String>,
    pub owned_pid: Option<u32>,
    pub registered_connections: u32,
    pub external_cloudflared_services: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicEndpointCheck {
    pub reachable: bool,
    pub status_code: Option<u16>,
    pub diagnosis: String,
    pub error_kind: String,
}

#[derive(Default)]
struct ProbeCache {
    checked: Option<std::time::Instant>,
    binary: Option<PathBuf>,
    version: Option<String>,
    services: Vec<String>,
}

fn bounded_output(mut command: Command) -> Option<String> {
    use std::io::Read;
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.by_ref().take(65536).read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() { return None; }
                return reader.join().ok();
            }
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

pub struct TunnelManager {
    ctx: Arc<AppContext>,
    state: Arc<Mutex<TunnelState>>,
    child: Arc<Mutex<Option<Child>>>,
    owned_pid: Arc<Mutex<Option<u32>>>,
    registered_connections: Arc<Mutex<u32>>,
    last_error: Arc<Mutex<Option<String>>>,
    want_running: Arc<AtomicBool>,
    supervisor_active: Arc<AtomicBool>,
    http: reqwest::Client,
    probe_cache: Arc<Mutex<ProbeCache>>,
    probe_running: Arc<AtomicBool>,
}

impl TunnelManager {
    pub fn new(ctx: Arc<AppContext>) -> Self {
        Self {
            ctx,
            state: Arc::new(Mutex::new(TunnelState::Stopped)),
            child: Arc::new(Mutex::new(None)),
            owned_pid: Arc::new(Mutex::new(None)),
            registered_connections: Arc::new(Mutex::new(0)),
            last_error: Arc::new(Mutex::new(None)),
            want_running: Arc::new(AtomicBool::new(false)),
            supervisor_active: Arc::new(AtomicBool::new(false)),
            probe_cache: Arc::new(Mutex::new(ProbeCache::default())),
            probe_running: Arc::new(AtomicBool::new(false)),
            http: reqwest::Client::builder()
                .user_agent("UnyDesk/1.1")
                .timeout(std::time::Duration::from_secs(20))
                .build()
                .unwrap(),
        }
    }

    pub fn normalize_hostname(raw: &str) -> String {
        let mut s = raw.trim().to_lowercase();
        if let Some(rest) = s.strip_prefix("https://") {
            s = rest.to_string();
        } else if let Some(rest) = s.strip_prefix("http://") {
            s = rest.to_string();
        }
        if let Some((host_only, _)) = s.split_once('/') {
            s = host_only.to_string();
        }
        s.trim_end_matches('.').to_string()
    }

    pub fn validate_hostname(raw: &str) -> UnyResult<String> {
        let host = Self::normalize_hostname(raw);
        if host.is_empty() {
            return Err(UnyError::new(
                ErrorCode::CfEndpointUnreachable,
                Severity::Warning,
                "Hostname cannot be empty",
                "Empty hostname",
                "No public domain entered",
                "Enter a valid public domain, e.g. unydesk.example.com",
                false,
            ));
        }
        if !host.contains('.') || host.contains(' ') {
            return Err(UnyError::new(
                ErrorCode::CfEndpointUnreachable,
                Severity::Warning,
                "Invalid hostname format",
                format!("hostname={host}"),
                "Hostname must be a valid domain name with a TLD",
                "Use a real domain like unydesk.yourdomain.com",
                false,
            ));
        }
        let tld = host.rsplit('.').next().unwrap_or("");
        let reserved = ["mcp", "local", "localhost", "internal", "lan", "home", "test", "invalid"];
        if reserved.contains(&tld) {
            return Err(UnyError::new(
                ErrorCode::CfEndpointUnreachable,
                Severity::Warning,
                format!("Domain zone '.{tld}' does not exist in public DNS"),
                format!("hostname={host}"),
                format!("'.{tld}' is not a valid public DNS top-level domain; ChatGPT cannot reach it"),
                "Use a real public domain managed in Cloudflare DNS (e.g. unydesk.primegate.kz)",
                false,
            ));
        }
        Ok(host)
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

    fn version_for(bin: &PathBuf) -> Option<String> {
        let mut cmd = Command::new(bin);
        cmd.arg("--version");
        bounded_output(cmd)?.lines().map(str::trim).find(|line| !line.is_empty()).map(str::to_owned)
    }

    pub fn detect_version(&self) -> Option<String> {
        Self::version_for(&self.find_binary()?)
    }

    pub fn detect_external_services() -> Vec<String> {
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", "Get-Service -Name '*cloudflared*' -ErrorAction SilentlyContinue | ForEach-Object { \"$($_.Name):$($_.Status)\" }"]);
        bounded_output(cmd).unwrap_or_default().lines().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
    }

    fn cached_probe(&self, bin: &Option<PathBuf>) -> (Option<String>, Vec<String>) {
        let cache = self.probe_cache.lock();
        let stale = cache.checked.map_or(true, |t| t.elapsed().as_secs() >= 60) || cache.binary != *bin;
        let snapshot = (if cache.binary == *bin { cache.version.clone() } else { None }, cache.services.clone());
        drop(cache);
        if stale && !self.probe_running.swap(true, Ordering::AcqRel) {
            let cache = self.probe_cache.clone();
            let running = self.probe_running.clone();
            let binary = bin.clone();
            let running_for_thread = running.clone();
            if std::thread::Builder::new().name("unydesk-tunnel-probe".into()).spawn(move || {
                let version = binary.as_ref().and_then(Self::version_for);
                let services = Self::detect_external_services();
                *cache.lock() = ProbeCache { checked: Some(std::time::Instant::now()), binary, version, services };
                running_for_thread.store(false, Ordering::Release);
            }).is_err() {
                running.store(false, Ordering::Release);
            }
        }
        snapshot
    }

    pub fn save_tunnel_credentials(
        &self,
        tunnel_id: &str,
        hostname: &str,
        token: Option<&str>,
    ) -> UnyResult<()> {
        let clean_host = Self::validate_hostname(hostname)?;
        {
            let mut cfg = self.ctx.config.lock();
            cfg.tunnel.tunnel_id = tunnel_id.trim().to_string();
            cfg.tunnel.hostname = clean_host;
            cfg.tunnel.enabled = true;
            cfg.save(&self.ctx.paths.config_file)?;
        }
        if let Some(tok) = token {
            let trimmed = tok.trim();
            if !trimmed.is_empty() {
                // Strip accidental "cloudflared tunnel run --token " prefix if user pasted full CLI
                let clean_tok = trimmed
                    .split_whitespace()
                    .last()
                    .unwrap_or(trimmed);
                self.ctx.secrets.set(KEY_CF_TOKEN, clean_tok)?;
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
                arr.iter()
                    .find(|a| a["name"].as_str() == Some("cloudflared-windows-amd64.exe"))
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

    fn spawn_owned_process(&self, bin: &PathBuf, token: &str) -> UnyResult<u32> {
        *self.state.lock() = TunnelState::Starting;
        *self.registered_connections.lock() = 0;
        *self.last_error.lock() = None;

        // Run directly as an owned child process (never `cloudflared service install`),
        // so it never conflicts with other Cloudflared services on the machine.
        let mut child = Command::new(bin)
            .args(["tunnel", "--no-autoupdate", "run"])
            .env("TUNNEL_TOKEN", token)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| {
                *self.state.lock() = TunnelState::Error;
                *self.last_error.lock() = Some(e.to_string());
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
        *self.owned_pid.lock() = Some(pid);

        if let Some(stderr) = child.stderr.take() {
            let state_ref = self.state.clone();
            let reg_ref = self.registered_connections.clone();
            let err_ref = self.last_error.clone();
            let ctx_ref = self.ctx.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines().map_while(Result::ok) {
                    let clean = ctx_ref.secrets.redact_text(&line);
                    if clean.contains("Registered tunnel connection") || (clean.contains("Connection ") && clean.contains("registered")) {
                        let mut count = reg_ref.lock();
                        *count += 1;
                        *state_ref.lock() = TunnelState::Connected;
                        ctx_ref.log("info", "CF", format!("Cloudflare tunnel connection registered ({count})"), None);
                    } else if clean.contains("ERR ") {
                        *err_ref.lock() = Some(clean.clone());
                        ctx_ref.log("warn", "CF", "cloudflared error", Some(clean));
                    } else if clean.contains("Unregistered tunnel connection") || clean.contains("Lost connection") {
                        let mut count = reg_ref.lock();
                        *count = count.saturating_sub(1);
                        if *count == 0 {
                            *state_ref.lock() = TunnelState::Reconnecting;
                        }
                    }
                }
            });
        }

        *self.state.lock() = TunnelState::Registering;
        *self.child.lock() = Some(child);
        self.ctx.log(
            "info",
            "CF",
            format!("Started owned cloudflared process (pid={pid}); awaiting tunnel registration"),
            None,
        );
        Ok(pid)
    }

    pub async fn start(&self) -> UnyResult<()> {
        if self.owned_pid.lock().is_some() {
            return Ok(());
        }

        let bin = self.ensure_binary().await?;
        let token = self.ctx.secrets.get(KEY_CF_TOKEN).ok_or_else(|| {
            *self.state.lock() = TunnelState::Error;
            *self.last_error.lock() = Some("Missing Cloudflare Tunnel Token".to_string());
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

        self.want_running.store(true, Ordering::SeqCst);
        self.spawn_owned_process(&bin, &token)?;

        // Start background supervisor for auto-reconnect on network drop / sleep wake
        if !self.supervisor_active.swap(true, Ordering::SeqCst) {
            let want = self.want_running.clone();
            let active = self.supervisor_active.clone();
            let child_lock = self.child.clone();
            let pid_lock = self.owned_pid.clone();
            let state_lock = self.state.clone();
            let reg_lock = self.registered_connections.clone();
            let err_lock = self.last_error.clone();
            let ctx = self.ctx.clone();

            tokio::spawn(async move {
                let mut backoff_secs = 2u64;
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    if !want.load(Ordering::SeqCst) {
                        break;
                    }

                    let exited = {
                        let mut guard = child_lock.lock();
                        if let Some(ref mut c) = *guard {
                            matches!(c.try_wait(), Ok(Some(_)))
                        } else {
                            true
                        }
                    };

                    if exited && want.load(Ordering::SeqCst) {
                        *pid_lock.lock() = None;
                        *reg_lock.lock() = 0;
                        *state_lock.lock() = TunnelState::Reconnecting;
                        ctx.log(
                            "warn",
                            "CF",
                            format!("Owned cloudflared exited; reconnecting in {backoff_secs}s"),
                            None,
                        );
                        tokio::time::sleep(std::time::Duration::from_secs(backoff_secs)).await;
                        if !want.load(Ordering::SeqCst) {
                            break;
                        }
                        backoff_secs = (backoff_secs * 2).min(30);

                        let local_bin = ctx.paths.bin_dir.join("cloudflared.exe");
                        let bin_path = if local_bin.is_file() {
                            Some(local_bin)
                        } else {
                            None
                        };
                        if let (Some(b), Some(tok)) = (bin_path, ctx.secrets.get(KEY_CF_TOKEN)) {
                            if let Ok(mut c) = Command::new(&b)
                                .args(["tunnel", "--no-autoupdate", "run"])
                                .env("TUNNEL_TOKEN", &tok)
                                .stdin(Stdio::null())
                                .stdout(Stdio::null())
                                .stderr(Stdio::null())
                                .creation_flags(CREATE_NO_WINDOW)
                                .spawn()
                            {
                                let npid = c.id();
                                let _ = ctx.jobs.assign_pid(npid);
                                *pid_lock.lock() = Some(npid);
                                *child_lock.lock() = Some(c);
                                *state_lock.lock() = TunnelState::Registering;
                                // Verify if process stays alive 4s -> Connected if no stderr reader
                                tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                                if let Some(ref mut ch) = *child_lock.lock() {
                                    if matches!(ch.try_wait(), Ok(None)) {
                                        *state_lock.lock() = TunnelState::Connected;
                                        backoff_secs = 2;
                                    }
                                }
                            } else {
                                *err_lock.lock() = Some("Reconnect spawn failed".to_string());
                            }
                        }
                    } else {
                        backoff_secs = 2;
                    }
                }
                active.store(false, Ordering::SeqCst);
            });
        }

        Ok(())
    }

    pub fn stop(&self) {
        self.want_running.store(false, Ordering::SeqCst);
        if let Some(mut child) = self.child.lock().take() {
            let pid = child.id();
            let _ = child.kill();
            let _ = child.wait();
            self.ctx
                .log("info", "CF", format!("Stopped owned cloudflared instance (pid={pid})"), None);
        }
        *self.owned_pid.lock() = None;
        *self.registered_connections.lock() = 0;
        *self.state.lock() = TunnelState::Stopped;
    }

    pub async fn verify_endpoint(&self) -> UnyResult<bool> {
        let chk = self.check_public_endpoint().await;
        if chk.reachable {
            Ok(true)
        } else {
            Err(UnyError::new(
                ErrorCode::CfEndpointUnreachable,
                Severity::Warning,
                chk.diagnosis,
                chk.error_kind,
                "Public endpoint check failed",
                "Verify Cloudflare Tunnel is connected and Public Hostname routes to http://127.0.0.1:<port>",
                true,
            ))
        }
    }

    pub async fn check_public_endpoint(&self) -> PublicEndpointCheck {
        let host = self.ctx.config.lock().tunnel.hostname.clone();
        if host.is_empty() {
            return PublicEndpointCheck {
                reachable: false,
                status_code: None,
                diagnosis: "Hostname is not configured".to_string(),
                error_kind: "missing_hostname".to_string(),
            };
        }

        // 1. DNS check
        let dns_ok = (host.as_str(), 443u16).to_socket_addrs().is_ok();
        if !dns_ok {
            return PublicEndpointCheck {
                reachable: false,
                status_code: None,
                diagnosis: format!("DNS resolution failed for {host}"),
                error_kind: "dns_error".to_string(),
            };
        }

        // 2. HTTPS /health check
        let url = format!("https://{host}/health");
        match self.http.get(&url).send().await {
            Ok(resp) => {
                let code = resp.status().as_u16();
                if resp.status().is_success() {
                    PublicEndpointCheck {
                        reachable: true,
                        status_code: Some(code),
                        diagnosis: "Public HTTPS endpoint is reachable and healthy".to_string(),
                        error_kind: "ok".to_string(),
                    }
                } else if code == 530 {
                    PublicEndpointCheck {
                        reachable: false,
                        status_code: Some(code),
                        diagnosis: "Cloudflare Error 1033 (HTTP 530): Tunnel is not connected to Cloudflare edge".to_string(),
                        error_kind: "cf_tunnel_disconnected".to_string(),
                    }
                } else if code == 502 {
                    PublicEndpointCheck {
                        reachable: false,
                        status_code: Some(code),
                        diagnosis: "Cloudflare Bad Gateway (HTTP 502): Tunnel is connected, but local UnyDesk MCP server is unreachable".to_string(),
                        error_kind: "local_origin_unreachable".to_string(),
                    }
                } else {
                    PublicEndpointCheck {
                        reachable: false,
                        status_code: Some(code),
                        diagnosis: format!("Public endpoint returned HTTP {code}"),
                        error_kind: "http_error".to_string(),
                    }
                }
            }
            Err(e) => {
                let msg = e.to_string();
                let kind = if msg.contains("tls") || msg.contains("certificate") || msg.contains("ssl") {
                    "tls_error"
                } else if msg.contains("timed out") {
                    "timeout"
                } else {
                    "network_error"
                };
                PublicEndpointCheck {
                    reachable: false,
                    status_code: None,
                    diagnosis: format!("HTTPS request failed: {msg}"),
                    error_kind: kind.to_string(),
                }
            }
        }
    }

    pub fn status(&self) -> TunnelStatus {
        let bin = self.find_binary();
        let (bin_ver, external_services) = self.cached_probe(&bin);
        let cfg = self.ctx.config.lock();
        let hostname = cfg.tunnel.hostname.clone();
        let tunnel_id = cfg.tunnel.tunnel_id.clone();
        drop(cfg);

        let mcp_url = if hostname.is_empty() {
            None
        } else {
            Some(format!("https://{hostname}/mcp"))
        };

        TunnelStatus {
            state: *self.state.lock(),
            binary_present: bin.is_some(),
            binary_path: bin.map(|p| p.to_string_lossy().to_string()),
            binary_version: bin_ver,
            has_token: self.ctx.secrets.get(KEY_CF_TOKEN).is_some(),
            hostname,
            tunnel_id,
            mcp_url,
            last_error: self.last_error.lock().clone(),
            owned_pid: *self.owned_pid.lock(),
            registered_connections: *self.registered_connections.lock(),
            external_cloudflared_services: external_services,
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

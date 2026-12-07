use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::TcpListener;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use unydesk_core::{AppContext, ErrorCode, Severity, UnyError, UnyResult};

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedBrowser {
    pub id: String,
    pub name: String,
    pub executable: String,
    pub supports_cdp: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserTab {
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(rename = "type")]
    pub target_type: String,
    #[serde(rename = "webSocketDebuggerUrl")]
    pub ws_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserStatus {
    pub running: bool,
    pub browser_name: Option<String>,
    pub cdp_port: Option<u16>,
    pub tabs: Vec<BrowserTab>,
    pub detected_browsers: Vec<DetectedBrowser>,
}

pub struct BrowserManager {
    ctx: Arc<AppContext>,
    child: Mutex<Option<Child>>,
    cdp_port: Mutex<Option<u16>>,
    active_browser: Mutex<Option<String>>,
    user_tabs_cache: Mutex<Vec<BrowserTab>>,
    http: reqwest::Client,
}

impl BrowserManager {
    pub fn new(ctx: Arc<AppContext>) -> Self {
        Self {
            ctx,
            child: Mutex::new(None),
            cdp_port: Mutex::new(None),
            active_browser: Mutex::new(None),
            user_tabs_cache: Mutex::new(Vec::new()),
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .unwrap(),
        }
    }

    pub fn detect_browsers(&self) -> Vec<DetectedBrowser> {
        let local_app = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
        let pf86 = std::env::var("ProgramFiles(x86)")
            .unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());

        let candidates = vec![
            (
                "edge",
                "Microsoft Edge",
                true,
                vec![
                    format!("{pf86}\\Microsoft\\Edge\\Application\\msedge.exe"),
                    format!("{pf}\\Microsoft\\Edge\\Application\\msedge.exe"),
                ],
            ),
            (
                "chrome",
                "Google Chrome",
                true,
                vec![
                    format!("{pf}\\Google\\Chrome\\Application\\chrome.exe"),
                    format!("{pf86}\\Google\\Chrome\\Application\\chrome.exe"),
                    format!("{local_app}\\Google\\Chrome\\Application\\chrome.exe"),
                ],
            ),
            (
                "brave",
                "Brave",
                true,
                vec![
                    format!("{pf}\\BraveSoftware\\Brave-Browser\\Application\\brave.exe"),
                    format!("{local_app}\\BraveSoftware\\Brave-Browser\\Application\\brave.exe"),
                ],
            ),
            (
                "firefox",
                "Mozilla Firefox",
                false,
                vec![
                    format!("{pf}\\Mozilla Firefox\\firefox.exe"),
                    format!("{pf86}\\Mozilla Firefox\\firefox.exe"),
                ],
            ),
        ];

        let mut found = Vec::new();
        for (id, name, cdp, paths) in candidates {
            for p in paths {
                if PathBuf::from(&p).is_file() {
                    found.push(DetectedBrowser {
                        id: id.to_string(),
                        name: name.to_string(),
                        executable: p,
                        supports_cdp: cdp,
                    });
                    break;
                }
            }
        }
        found
    }

    pub async fn ensure_ai_browser_running(&self, headless: bool) -> UnyResult<u16> {
        let existing_port = *self.cdp_port.lock();
        if let Some(port) = existing_port {
            if self.http.get(format!("http://127.0.0.1:{port}/json/version")).send().await.is_ok() {
                return Ok(port);
            }
        }

        let browsers = self.detect_browsers();
        let chosen = browsers
            .into_iter()
            .find(|b| b.supports_cdp)
            .ok_or_else(|| {
                UnyError::new(
                    ErrorCode::BrwNotFound,
                    Severity::Error,
                    "No Chromium-based browser found",
                    "Edge, Chrome, or Brave executable not detected",
                    "Browser not installed in standard Windows paths",
                    "Install Microsoft Edge or Google Chrome",
                    false,
                )
            })?;

        let port = pick_free_loopback_port()?;
        let profile_dir = self.ctx.paths.data_dir.join("ai_browser_profile");
        let _ = std::fs::create_dir_all(&profile_dir);

        let mut cmd = Command::new(&chosen.executable);
        cmd.arg(format!("--remote-debugging-port={port}"))
            .arg("--remote-debugging-address=127.0.0.1")
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-background-networking")
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);

        if headless {
            cmd.arg("--headless=new");
        }

        let child = cmd.spawn().map_err(|e| {
            UnyError::new(
                ErrorCode::BrwCdpConnectFailed,
                Severity::Error,
                "Failed to launch AI browser",
                e.to_string(),
                "Executable failed to start",
                "Check antivirus or browser installation",
                true,
            )
        })?;

        let _ = self.ctx.jobs.assign_pid(child.id());
        *self.child.lock() = Some(child);
        *self.cdp_port.lock() = Some(port);
        *self.active_browser.lock() = Some(chosen.name.clone());

        // Wait up to 6s for CDP readiness
        for _ in 0..30 {
            if self
                .http
                .get(format!("http://127.0.0.1:{port}/json/version"))
                .send()
                .await
                .is_ok()
            {
                self.ctx.log(
                    "info",
                    "BRW",
                    format!("AI Browser ({}) started on loopback CDP port {}", chosen.name, port),
                    None,
                );
                return Ok(port);
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }

        Err(UnyError::new(
            ErrorCode::BrwCdpConnectFailed,
            Severity::Error,
            "AI browser CDP endpoint did not become ready",
            format!("127.0.0.1:{port} unreachable"),
            "Browser startup timed out",
            "Retry launching browser",
            true,
        ))
    }

    pub fn stop_ai_browser(&self) {
        if let Some(mut c) = self.child.lock().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        *self.cdp_port.lock() = None;
        *self.active_browser.lock() = None;
    }

    pub async fn list_tabs(&self) -> UnyResult<Vec<BrowserTab>> {
        let port = match *self.cdp_port.lock() {
            Some(p) => p,
            None => return Ok(Vec::new()),
        };
        let resp = self
            .http
            .get(format!("http://127.0.0.1:{port}/json/list"))
            .send()
            .await
            .map_err(|e| {
                UnyError::new(
                    ErrorCode::BrwCdpConnectFailed,
                    Severity::Warning,
                    "Failed to query browser tabs",
                    e.to_string(),
                    "AI browser not running",
                    "Start AI browser first",
                    true,
                )
            })?;
        let tabs: Vec<BrowserTab> = resp.json().await.unwrap_or_default();
        Ok(tabs.into_iter().filter(|t| t.target_type == "page").collect())
    }

    pub async fn open_tab(&self, url: &str) -> UnyResult<BrowserTab> {
        let port = self.ensure_ai_browser_running(true).await?;
        let encoded = url::form_urlencoded::byte_serialize(url.as_bytes()).collect::<String>();
        let resp = self
            .http
            .put(format!("http://127.0.0.1:{port}/json/new?{url}"))
            .send()
            .await;

        let tab = match resp {
            Ok(r) if r.status().is_success() => r.json::<BrowserTab>().await.map_err(|e| {
                UnyError::new(
                    ErrorCode::BrwActionFailed,
                    Severity::Error,
                    "Failed to parse new tab response",
                    e.to_string(),
                    "Unexpected CDP response",
                    "Retry",
                    true,
                )
            })?,
            _ => {
                let _ = encoded;
                // Fallback GET /json/new
                self.http
                    .get(format!("http://127.0.0.1:{port}/json/new?{url}"))
                    .send()
                    .await
                    .map_err(|e| {
                        UnyError::new(
                            ErrorCode::BrwActionFailed,
                            Severity::Error,
                            "Failed to open tab",
                            e.to_string(),
                            "CDP request failed",
                            "Retry",
                            true,
                        )
                    })?
                    .json::<BrowserTab>()
                    .await
                    .map_err(|e| {
                        UnyError::new(
                            ErrorCode::BrwActionFailed,
                            Severity::Error,
                            "Invalid CDP new tab payload",
                            e.to_string(),
                            "CDP JSON error",
                            "Retry",
                            true,
                        )
                    })?
            }
        };

        self.ctx
            .log("info", "BRW", format!("Opened AI tab {} -> {}", tab.id, url), None);
        Ok(tab)
    }

    pub async fn close_tab(&self, tab_id: &str) -> UnyResult<()> {
        let port = (*self.cdp_port.lock()).ok_or_else(|| {
            UnyError::new(
                ErrorCode::BrwCdpConnectFailed,
                Severity::Warning,
                "AI browser not running",
                "No CDP port",
                "Browser stopped",
                "Start browser",
                false,
            )
        })?;
        self.http
            .get(format!("http://127.0.0.1:{port}/json/close/{tab_id}"))
            .send()
            .await
            .map_err(|e| {
                UnyError::new(
                    ErrorCode::BrwTabNotFound,
                    Severity::Warning,
                    "Failed to close tab",
                    e.to_string(),
                    "Tab ID not found",
                    "Refresh tab list",
                    false,
                )
            })?;
        Ok(())
    }

    async fn cdp_call(&self, tab_id: &str, method: &str, params: Value) -> UnyResult<Value> {
        let tabs = self.list_tabs().await?;
        let tab = tabs
            .into_iter()
            .find(|t| t.id == tab_id)
            .ok_or_else(|| {
                UnyError::new(
                    ErrorCode::BrwTabNotFound,
                    Severity::Warning,
                    "Target tab ID not found",
                    format!("tab_id={tab_id}"),
                    "Tab was closed or ID is invalid",
                    "Call list_tabs to get valid IDs",
                    false,
                )
            })?;

        let ws_url = tab.ws_url.ok_or_else(|| {
            UnyError::new(
                ErrorCode::BrwCdpConnectFailed,
                Severity::Error,
                "Tab has no WebSocket debugger URL",
                format!("tab_id={tab_id}"),
                "Another debugger may be attached",
                "Reopen tab",
                false,
            )
        })?;

        let (mut ws, _) = connect_async(&ws_url).await.map_err(|e| {
            UnyError::new(
                ErrorCode::BrwCdpConnectFailed,
                Severity::Error,
                "Failed to connect to tab CDP WebSocket",
                e.to_string(),
                "WebSocket handshake failed",
                "Retry",
                true,
            )
        })?;

        let req_id = 1u64;
        let payload = json!({
            "id": req_id,
            "method": method,
            "params": params
        });
        ws.send(Message::Text(payload.to_string())).await.map_err(|e| {
            UnyError::new(
                ErrorCode::BrwActionFailed,
                Severity::Error,
                "Failed to send CDP command",
                e.to_string(),
                "WebSocket write error",
                "Retry",
                true,
            )
        })?;

        while let Some(msg) = ws.next().await {
            if let Ok(Message::Text(txt)) = msg {
                if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                    if val.get("id").and_then(|v| v.as_u64()) == Some(req_id) {
                        if let Some(err) = val.get("error") {
                            return Err(UnyError::new(
                                ErrorCode::BrwActionFailed,
                                Severity::Warning,
                                "CDP command returned error",
                                err.to_string(),
                                "Page or script rejected command",
                                "Check selector/URL",
                                false,
                            ));
                        }
                        return Ok(val.get("result").cloned().unwrap_or(Value::Null));
                    }
                }
            }
        }

        Err(UnyError::new(
            ErrorCode::BrwActionFailed,
            Severity::Error,
            "CDP WebSocket closed before response",
            format!("method={method}"),
            "Tab navigated or closed mid-command",
            "Retry",
            true,
        ))
    }

    pub async fn navigate(&self, tab_id: &str, url: &str) -> UnyResult<Value> {
        self.cdp_call(tab_id, "Page.navigate", json!({ "url": url })).await
    }

    pub async fn get_dom(&self, tab_id: &str) -> UnyResult<String> {
        let res = self
            .cdp_call(
                tab_id,
                "Runtime.evaluate",
                json!({
                    "expression": "document.documentElement ? document.documentElement.outerHTML : ''",
                    "returnByValue": true
                }),
            )
            .await?;
        Ok(res["result"]["value"].as_str().unwrap_or_default().to_string())
    }

    pub async fn evaluate_js(&self, tab_id: &str, expression: &str) -> UnyResult<Value> {
        self.cdp_call(
            tab_id,
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "returnByValue": true,
                "awaitPromise": true
            }),
        )
        .await
    }

    pub async fn screenshot_tab(&self, tab_id: &str) -> UnyResult<String> {
        let res = self
            .cdp_call(
                tab_id,
                "Page.captureScreenshot",
                json!({ "format": "png" }),
            )
            .await?;
        Ok(res["data"].as_str().unwrap_or_default().to_string())
    }

    pub fn update_user_tabs(&self, tabs: Vec<BrowserTab>) {
        *self.user_tabs_cache.lock() = tabs;
    }

    pub fn user_tabs(&self) -> Vec<BrowserTab> {
        self.user_tabs_cache.lock().clone()
    }

    pub async fn status(&self) -> BrowserStatus {
        let port = *self.cdp_port.lock();
        let tabs = self.list_tabs().await.unwrap_or_default();
        BrowserStatus {
            running: port.is_some(),
            browser_name: self.active_browser.lock().clone(),
            cdp_port: port,
            tabs,
            detected_browsers: self.detect_browsers(),
        }
    }
}

fn pick_free_loopback_port() -> UnyResult<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| {
        UnyError::new(
            ErrorCode::BrwCdpConnectFailed,
            Severity::Error,
            "Failed to allocate loopback port for CDP",
            e.to_string(),
            "No ephemeral ports available",
            "Close unused network connections",
            true,
        )
    })?;
    Ok(listener.local_addr().unwrap().port())
}

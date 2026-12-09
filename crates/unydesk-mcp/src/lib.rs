pub mod tools;
pub mod tasks;

use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::oneshot;
use tower_http::cors::CorsLayer;
use unydesk_audio::AudioManager;
use unydesk_auth::AuthManager;
use unydesk_browser::BrowserManager;
use unydesk_cli::CliManager;
use unydesk_core::{AgentRunState, AppContext, ErrorCode, Severity, UnyError, UnyResult};
use unydesk_tunnel::TunnelManager;
use unydesk_updater::UpdateManager;
use unydesk_vision::VisionManager;
use unydesk_workspace::WorkspaceManager;

pub struct McpServices {
    pub ctx: Arc<AppContext>,
    pub auth: Arc<AuthManager>,
    pub workspace: Arc<WorkspaceManager>,
    pub browser: Arc<BrowserManager>,
    pub cli: Arc<CliManager>,
    pub vision: Arc<VisionManager>,
    pub audio: Arc<AudioManager>,
    pub tunnel: Arc<TunnelManager>,
    pub updater: Arc<UpdateManager>,
    pub tasks: Arc<tasks::TaskCoordinator>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
}

impl JsonRpcResponse {
    pub fn ok(id: Option<Value>, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: Option<Value>, code: i64, message: impl Into<String>, data: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(json!({
                "code": code,
                "message": message.into(),
                "data": data
            })),
        }
    }
}

pub struct McpServerHandle {
    shutdown_tx: parking_lot::Mutex<Option<oneshot::Sender<()>>>,
    pub bind_addr: SocketAddr,
}

impl McpServerHandle {
    pub fn stop(&self) {
        if let Some(tx) = self.shutdown_tx.lock().take() {
            let _ = tx.send(());
        }
    }
}

pub async fn start_http_server(
    services: Arc<McpServices>,
    port: u16,
) -> UnyResult<McpServerHandle> {
    let app = Router::new()
        .route("/health", get(handle_health))
        .route("/.well-known/oauth-protected-resource", get(handle_protected_resource))
        .route("/.well-known/oauth-protected-resource/mcp", get(handle_protected_resource))
        .route("/.well-known/oauth-authorization-server", get(handle_auth_server_meta))
        .route("/oauth/register", post(handle_oauth_register))
        .route("/oauth/authorize", get(handle_oauth_authorize))
        .route("/oauth/authorize/status", get(handle_oauth_authorize_status))
        .route("/oauth/token", post(handle_oauth_token))
        .route("/mcp", post(handle_mcp_post).get(handle_mcp_get).delete(handle_mcp_delete))
        .layer(CorsLayer::permissive())
        .with_state(services.clone());

    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let listener = tokio::net::TcpListener::bind(addr).await.map_err(|e| {
        UnyError::new(
            ErrorCode::McpBindFailed,
            Severity::Critical,
            "Failed to bind local MCP HTTP server",
            format!("addr={addr}: {e}"),
            "Port already in use by another instance or application",
            "Change local_mcp_port in Settings or stop conflicting process",
            true,
        )
    })?;
    let actual_addr = listener.local_addr().unwrap();
    let (tx, rx) = oneshot::channel::<()>();

    tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = rx.await;
            })
            .await;
    });

    services.ctx.log(
        "info",
        "MCP",
        format!("Streamable HTTP MCP server listening on http://{actual_addr}/mcp"),
        None,
    );

    Ok(McpServerHandle {
        shutdown_tx: parking_lot::Mutex::new(Some(tx)),
        bind_addr: actual_addr,
    })
}

async fn handle_health(State(svc): State<Arc<McpServices>>) -> Json<Value> {
    Json(json!({
        "status": "ok",
        "service": "UnyDesk",
        "version": env!("CARGO_PKG_VERSION"),
        "agent_state": *svc.ctx.agent_state.lock(),
    }))
}

fn base_public_url(svc: &McpServices, headers: &HeaderMap) -> String {
    let host_cfg = svc.ctx.config.lock().tunnel.hostname.clone();
    if !host_cfg.is_empty() {
        return format!("https://{host_cfg}");
    }
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("http");
    if let Some(h) = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get("host"))
        .and_then(|v| v.to_str().ok())
    {
        return format!("{proto}://{h}");
    }
    format!("http://127.0.0.1:{}", svc.ctx.config.lock().tunnel.local_mcp_port)
}

async fn handle_protected_resource(
    State(svc): State<Arc<McpServices>>,
    headers: HeaderMap,
) -> Json<Value> {
    let base = base_public_url(&svc, &headers);
    Json(json!({
        "resource": format!("{base}/mcp"),
        "authorization_servers": [base],
        "bearer_methods_supported": ["header"],
        "scopes_supported": ["mcp:tools"]
    }))
}

async fn handle_auth_server_meta(
    State(svc): State<Arc<McpServices>>,
    headers: HeaderMap,
) -> Json<Value> {
    let base = base_public_url(&svc, &headers);
    Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/oauth/authorize"),
        "token_endpoint": format!("{base}/oauth/token"),
        "registration_endpoint": format!("{base}/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none", "client_secret_post", "client_secret_basic"],
        "scopes_supported": ["mcp:tools"]
    }))
}

#[derive(Deserialize)]
struct RegisterReq {
    #[serde(default)]
    client_name: String,
    #[serde(default)]
    redirect_uris: Vec<String>,
}

async fn handle_oauth_register(
    State(svc): State<Arc<McpServices>>,
    Json(req): Json<RegisterReq>,
) -> Response {
    match svc.auth.register_client(req.client_name, req.redirect_uris.clone()) {
        Ok(client) => (
            StatusCode::CREATED,
            Json(json!({
                "client_id": client.client_id,
                "client_name": client.client_name,
                "redirect_uris": client.redirect_uris,
                "token_endpoint_auth_method": "none"
            })),
        )
            .into_response(),
        Err(e) => {
            svc.ctx.log("warn", "AUTH", "Rejected client registration", Some(e.to_string()));
            (StatusCode::CONFLICT, Json(json!({ "error": "access_denied", "error_description": e.message }))).into_response()
        }
    }
}

async fn handle_oauth_authorize(
    State(svc): State<Arc<McpServices>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let client_id = q.get("client_id").cloned().unwrap_or_default();
    let redirect_uri = q.get("redirect_uri").cloned().unwrap_or_default();
    let state = q.get("state").cloned().unwrap_or_default();
    let code_challenge = q.get("code_challenge").cloned().unwrap_or_default();
    let code_challenge_method = q.get("code_challenge_method").cloned().unwrap_or_else(|| "S256".to_string());
    let resource = q.get("resource").cloned();

    let req = match svc.auth.start_authorization(
        client_id.clone(),
        "ChatGPT".to_string(),
        redirect_uri.clone(),
        state.clone(),
        code_challenge,
        code_challenge_method,
        resource,
    ) {
        Ok(r) => r,
        Err(e) => {
            svc.ctx.log("warn", "AUTH", "Authorization request rejected", Some(e.to_string()));
            return (
                StatusCode::FORBIDDEN,
                Html(format!(
                    "<!doctype html><html><body style='font-family:Segoe UI,sans-serif;background:#0d0f12;color:#eef0f3;padding:40px'>\
                    <h2>UnyDesk — Pairing Rejected</h2><p>{}</p><p style='color:#9ca3af'>{}</p></body></html>",
                    e.message, e.remediation
                )),
            )
                .into_response();
        }
    };

    svc.ctx.log("info", "AUTH", format!("OAuth authorization requested by client_id={client_id}"), None);

    if q.get("auto_poll").map(|v| v == "1").unwrap_or(false) {
        if let Ok((ruri, code, st)) = svc.auth.approve_pending_pairing() {
            let sep = if ruri.contains('?') { '&' } else { '?' };
            return Redirect::temporary(&format!("{ruri}{sep}code={code}&state={st}")).into_response();
        }
    }

    let request_id = req.request_id;
    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<title>UnyDesk — Authorization</title>
<style>
  body {{ font-family: "Segoe UI", sans-serif; background: #0d0f12; color: #eef0f3; margin: 0; display: grid; place-items: center; min-height: 100vh; }}
  .card {{ background: #14171c; border: 1px solid rgba(255,255,255,0.1); border-radius: 10px; padding: 28px 32px; max-width: 460px; width: 90%; }}
  h2 {{ margin: 0 0 8px 0; font-size: 18px; }}
  p {{ margin: 8px 0; color: #9ca3af; font-size: 13.5px; line-height: 1.5; }}
  .status {{ margin-top: 16px; padding: 10px 12px; border-radius: 6px; background: #1b1f26; border: 1px solid rgba(255,255,255,0.08); font-size: 13px; }}
  code {{ font-family: Consolas, monospace; color: #93c5fd; }}
</style>
</head>
<body>
  <div class="card">
    <h2>UnyDesk — Approve Connection</h2>
    <p>Open the <strong>UnyDesk</strong> desktop application on your Windows PC and click <strong>Approve pairing</strong> (Подтвердить сопряжение).</p>
    <p>Client ID: <code>{client_id}</code></p>
    <div id="status" class="status">Waiting for your confirmation in UnyDesk...</div>
  </div>
<script>
(function() {{
  const reqId = "{request_id}";
  const statusEl = document.getElementById("status");
  let ticks = 0;
  async function poll() {{
    ticks++;
    if (ticks > 300) {{
      statusEl.textContent = "Timed out waiting for confirmation. Please retry in ChatGPT.";
      return;
    }}
    try {{
      const res = await fetch("/oauth/authorize/status?request_id=" + encodeURIComponent(reqId), {{ cache: "no-store" }});
      const data = await res.json();
      if (data.status === "approved" && data.redirect_url) {{
        statusEl.textContent = "Approved! Redirecting back to ChatGPT...";
        window.location.replace(data.redirect_url);
        return;
      }}
      if (data.status === "denied" && data.redirect_url) {{
        statusEl.textContent = "Denied by user. Redirecting...";
        window.location.replace(data.redirect_url);
        return;
      }}
      if (data.status === "expired" || data.status === "not_found") {{
        statusEl.textContent = "Authorization request expired or cancelled. Please retry in ChatGPT.";
        return;
      }}
    }} catch (e) {{}}
    setTimeout(poll, 1000);
  }}
  poll();
}})();
</script>
</body>
</html>"#
    );

    Html(html).into_response()
}

async fn handle_oauth_authorize_status(
    State(svc): State<Arc<McpServices>>,
    Query(q): Query<HashMap<String, String>>,
) -> Json<Value> {
    let req_id = q.get("request_id").map(|s| s.as_str()).unwrap_or("");
    Json(svc.auth.check_authorization_status(req_id))
}

#[derive(Deserialize, Default)]
struct TokenReq {
    #[serde(default)]
    grant_type: String,
    code: Option<String>,
    client_id: Option<String>,
    redirect_uri: Option<String>,
    code_verifier: Option<String>,
    refresh_token: Option<String>,
}

async fn handle_oauth_token(
    State(svc): State<Arc<McpServices>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let ct = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();

    let mut req: TokenReq = if ct.contains("application/json") {
        serde_json::from_slice(&body).unwrap_or_default()
    } else {
        let mut map: HashMap<String, String> = HashMap::new();
        for (k, v) in url::form_urlencoded::parse(&body) {
            map.insert(k.into_owned(), v.into_owned());
        }
        TokenReq {
            grant_type: map.remove("grant_type").unwrap_or_default(),
            code: map.remove("code"),
            client_id: map.remove("client_id"),
            redirect_uri: map.remove("redirect_uri"),
            code_verifier: map.remove("code_verifier"),
            refresh_token: map.remove("refresh_token"),
        }
    };

    // Support client_secret_basic Authorization header
    if req.client_id.as_deref().unwrap_or("").is_empty() {
        if let Some(basic) = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Basic "))
        {
            use base64::{engine::general_purpose::STANDARD, Engine as _};
            if let Ok(decoded) = STANDARD.decode(basic.trim()) {
                if let Ok(pair) = String::from_utf8(decoded) {
                    if let Some((cid, _)) = pair.split_once(':') {
                        req.client_id = Some(cid.to_string());
                    }
                }
            }
        }
    }

    if req.grant_type == "refresh_token" {
        let rt = req.refresh_token.unwrap_or_default();
        return match svc.auth.refresh_access_token(&rt, req.client_id.as_deref()) {
            Ok((access_token, refresh_token, expires_in)) => {
                svc.ctx.log("info", "AUTH", "Refreshed OAuth access token", None);
                (
                    StatusCode::OK,
                    Json(json!({
                        "access_token": access_token,
                        "token_type": "Bearer",
                        "expires_in": expires_in,
                        "refresh_token": refresh_token
                    })),
                )
                    .into_response()
            }
            Err(e) => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid_grant", "error_description": e.message })),
            )
                .into_response(),
        };
    }

    let code = req.code.unwrap_or_default();
    let verifier = req.code_verifier.unwrap_or_default();

    match svc
        .auth
        .exchange_code(&code, req.client_id.as_deref(), req.redirect_uri.as_deref(), &verifier)
    {
        Ok((access_token, refresh_token, expires_in)) => {
            svc.ctx.log("info", "AUTH", "Issued OAuth access token via code exchange", None);
            (
                StatusCode::OK,
                Json(json!({
                    "access_token": access_token,
                    "token_type": "Bearer",
                    "expires_in": expires_in,
                    "refresh_token": refresh_token
                })),
            )
                .into_response()
        }
        Err(e) => {
            svc.ctx.log("warn", "AUTH", "OAuth token exchange failed", Some(e.to_string()));
            (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid_grant", "error_description": e.message })),
            )
                .into_response()
        }
    }
}

async fn handle_mcp_get(State(svc): State<Arc<McpServices>>, headers: HeaderMap) -> Response {
    if let Err(resp) = authenticate_headers(&svc, &headers) {
        return resp;
    }
    (StatusCode::METHOD_NOT_ALLOWED, "Use POST /mcp for Streamable HTTP JSON-RPC").into_response()
}

async fn handle_mcp_delete(State(svc): State<Arc<McpServices>>, headers: HeaderMap) -> Response {
    if let Err(resp) = authenticate_headers(&svc, &headers) {
        return resp;
    }
    (StatusCode::OK, Json(json!({ "closed": true }))).into_response()
}

#[axum::debug_handler]
async fn handle_mcp_post(
    State(svc): State<Arc<McpServices>>,
    headers: HeaderMap,
    Json(req): Json<JsonRpcRequest>,
) -> Response {
    let client = match authenticate_headers(&svc, &headers) {
        Ok(client) => client,
        Err(resp) => return resp,
    };

    let method = req.method.clone();
    let state = *svc.ctx.agent_state.lock();
    if state != AgentRunState::Running && req.method == "tools/call" {
        let resp = JsonRpcResponse::err(
            req.id,
            -32006,
            "UnyDesk agent is currently paused or stopped by the user",
            Some(json!({ "code": "UNY-MCP-0006", "state": state })),
        );
        return (StatusCode::OK, Json(resp)).into_response();
    }

    let is_init = method == "initialize";
    let resp = dispatch_rpc_as(&svc, req, &client.binding_id, &client.client_name).await;
    svc.auth.mark_mcp_verified(&client.binding_id, &method);

    if is_init {
        let sess_id = headers
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        (
            StatusCode::OK,
            [("Mcp-Session-Id", sess_id)],
            Json(resp),
        )
            .into_response()
    } else {
        (StatusCode::OK, Json(resp)).into_response()
    }
}

fn authenticate_headers(svc: &McpServices, headers: &HeaderMap) -> Result<unydesk_auth::PairedClient, Response> {
    let base = base_public_url(svc, headers);
    let auth_header = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let token = auth_header.strip_prefix("Bearer ").unwrap_or("").trim();
    let nonce = headers.get("x-unydesk-nonce").and_then(|v| v.to_str().ok());

    if token.is_empty() {
        return Err((
            StatusCode::UNAUTHORIZED,
            [(
                "WWW-Authenticate",
                format!("Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource/mcp\""),
            )],
            Json(json!({ "error": "UNY-AUTH-0001", "message": "Missing Bearer token" })),
        )
            .into_response());
    }

    let client = match svc.auth.validate_bearer(token, nonce) {
        Ok(client) => client,
        Err(e) => {
        svc.ctx.log("warn", "AUTH", "Rejected unauthorized MCP request", Some(e.to_string()));
        return Err((
            StatusCode::UNAUTHORIZED,
            [(
                "WWW-Authenticate",
                format!("Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource/mcp\""),
            )],
            Json(json!(e)),
        )
            .into_response());
        }
    };
    Ok(client)
}

pub async fn dispatch_rpc(svc: &Arc<McpServices>, req: JsonRpcRequest) -> JsonRpcResponse {
    dispatch_rpc_as(svc, req, "local-stdio", "Local STDIO agent").await
}

async fn dispatch_rpc_as(svc: &Arc<McpServices>, req: JsonRpcRequest, owner: &str, agent: &str) -> JsonRpcResponse {
    match req.method.as_str() {
        "initialize" => JsonRpcResponse::ok(
            req.id,
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {
                    "tools": { "listChanged": false }
                },
                "serverInfo": {
                    "name": "UnyDesk",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }),
        ),
        "notifications/initialized" | "ping" => JsonRpcResponse::ok(req.id, json!({})),
        "tools/list" => JsonRpcResponse::ok(req.id, json!({ "tools": tools::tool_definitions() })),
        "tools/call" => {
            let name = req.params["name"].as_str().unwrap_or("");
            let args = req.params["arguments"].clone();
            *svc.ctx.active_task.lock() = Some(name.to_string());
            svc.ctx.log("info", "MCP", format!("tools/call {name}"), None);

            let res = execute_coordinated(svc, owner, agent, name, args).await;
            *svc.ctx.active_task.lock() = None;

            match res {
                Ok(content) => JsonRpcResponse::ok(req.id, content),
                Err(err) => JsonRpcResponse::ok(
                    req.id,
                    json!({
                        "isError": true,
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&err).unwrap_or_else(|_| err.to_string())
                        }]
                    }),
                ),
            }
        }
        other => JsonRpcResponse::err(req.id, -32601, format!("Method not found: {other}"), None),
    }
}

fn task_error(message: &str) -> UnyError {
    UnyError::new(ErrorCode::McpInvalidParams, Severity::Warning, message, message, "Invalid or inaccessible task/command", "Use your own task and command identifiers", false)
}

async fn execute_coordinated(svc: &Arc<McpServices>, owner: &str, agent: &str, name: &str, args: Value) -> UnyResult<Value> {
    let id = args["task_id"].as_str();
    match name {
        "task_begin" => {
            let _gate = svc.tasks.gate.write().await;
            let title = svc.ctx.secrets.redact_text(req_str(&args, "title")?);
            let mode = args["mode"].as_str().unwrap_or("write");
            return tasks::text_task(svc.tasks.begin(&svc.cli, owner, agent, &title, mode)?);
        }
        "task_status" => {
            let _gate = svc.tasks.gate.read().await;
            return tasks::text_task(svc.tasks.status(&svc.cli, owner, req_str(&args,"task_id")?)?);
        }
        "task_finish" => {
            let _gate = svc.tasks.gate.write().await;
            let summary = svc.ctx.secrets.redact_text(args["summary"].as_str().unwrap_or(""));
            let task = svc.tasks.finish(&svc.cli, Some(owner), req_str(&args,"task_id")?, args["status"].as_str().unwrap_or("completed"), &summary)?;
            svc.ctx.log("info", "TASK", format!("{}: {} ({})", task.agent, task.title, task.status), Some(task.summary.clone()));
            return tasks::text_task(task);
        }
        _ => {}
    }
    let diagnostic = matches!(name,"uny_ping"|"uny_capabilities"|"sys_info"|"sys_processes"|"cli_discover");
    let read = diagnostic || matches!(name,"fs_read"|"fs_list"|"fs_metadata"|"fs_search"|"cli_status"|"cli_history");
    if read {
        let _gate = svc.tasks.gate.read().await;
        execute_authorized(svc, owner, name, id, read, diagnostic, &args).await
    } else {
        let _gate = svc.tasks.gate.write().await;
        execute_authorized(svc, owner, name, id, read, diagnostic, &args).await
    }
}
async fn execute_authorized(svc: &Arc<McpServices>, owner: &str, name: &str, id: Option<&str>, read: bool, diagnostic: bool, args: &Value) -> UnyResult<Value> {
    svc.tasks.authorize(&svc.cli, owner, id, read, diagnostic, name)?;
    if matches!(name,"cli_status"|"cli_cancel") && !svc.tasks.command_allowed(owner,id,req_str(args,"session_id")?) {
        return Err(task_error("Command session is not owned by this agent/task"));
    }
    if name == "cli_history" {
        let records = svc.cli.list_history().into_iter().filter(|r| svc.tasks.command_allowed(owner,id,&r.session_id)).collect::<Vec<_>>();
        return tasks::text_task(json!({"history": records}));
    }
    let result = execute_tool(svc,name,args.clone()).await?;
    if matches!(name,"cli_start"|"cli_run") {
        if let Some(s) = result["content"][0]["text"].as_str().and_then(|v| serde_json::from_str::<Value>(v).ok()) {
            if let Some(cid) = s["session_id"].as_str() {
                svc.tasks.record_command(owner,id,cid);
            }
        }
    }
    Ok(result)
}

async fn execute_tool(svc: &Arc<McpServices>, name: &str, args: Value) -> UnyResult<Value> {
    let text_ok = |v: Value| -> UnyResult<Value> {
        Ok(json!({
            "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default() }]
        }))
    };

    match name {
        "uny_ping" => text_ok(json!({
            "ok": true,
            "service": "UnyDesk",
            "version": env!("CARGO_PKG_VERSION"),
            "agent_state": *svc.ctx.agent_state.lock(),
            "portable": svc.ctx.paths.is_portable,
        })),
        "uny_capabilities" => text_ok(json!({
            "isolated_workspace": true,
            "browser_cdp": true,
            "cli_runners": ["powershell", "pwsh", "cmd"],
            "vision": ["window_capture", "region_capture", "windows_ocr", "video_frames"],
            "audio": {
                "loopback_supported": true,
                "loopback_enabled": svc.ctx.config.lock().system_audio_capture_enabled,
                "camera_forbidden": true,
                "microphone_forbidden": true
            }
        })),
        "sys_info" => text_ok(serde_json::to_value(svc.ctx.telemetry.snapshot()).unwrap()),
        "sys_processes" => {
            let filter = args["filter"].as_str().unwrap_or("").to_lowercase();
            let limit = args["limit"].as_u64().unwrap_or(50) as usize;
            let mut sys = sysinfo::System::new_all();
            sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            let procs: Vec<Value> = sys
                .processes()
                .iter()
                .filter(|(_, p)| {
                    filter.is_empty()
                        || p.name().to_string_lossy().to_lowercase().contains(&filter)
                })
                .take(limit)
                .map(|(pid, p)| {
                    json!({
                        "pid": pid.as_u32(),
                        "name": p.name().to_string_lossy(),
                        "memory_mb": p.memory() / (1024 * 1024)
                    })
                })
                .collect();
            text_ok(json!({ "processes": procs }))
        }
        "fs_read" => {
            let path = req_str(&args, "path")?;
            let bytes = std::fs::read(path).map_err(fs_err)?;
            let content = if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
                if bytes.len() % 2 != 0 { return Err(fs_err(std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid UTF-16 length"))); }
                let le = bytes[0] == 0xff;
                let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|b| if le { u16::from_le_bytes([b[0],b[1]]) } else { u16::from_be_bytes([b[0],b[1]]) }).collect();
                String::from_utf16(&units).map_err(|e| fs_err(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?
            } else { String::from_utf8(bytes).map_err(|e| fs_err(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))?.trim_start_matches('\u{feff}').to_owned() };
            let start = args["start_line"].as_u64().map(|n| n.saturating_sub(1) as usize);
            let end = args["end_line"].as_u64().map(|n| n as usize);
            let out = if start.is_some() || end.is_some() {
                let lines: Vec<&str> = content.lines().collect();
                let s = start.unwrap_or(0).min(lines.len());
                let e = end.unwrap_or(lines.len()).min(lines.len());
                if s > e { return Err(fs_err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "start_line exceeds end_line"))); }
                lines[s..e].join("\n")
            } else {
                content
            };
            Ok(json!({"content": [{"type":"text", "text": out}]}))
        }
        "fs_write" => {
            let path = req_str(&args, "path")?;
            let content = req_str(&args, "content")?;
            let append = args["append"].as_bool().unwrap_or(false);
            if let Some(p) = Path::new(path).parent() {
                let _ = std::fs::create_dir_all(p);
            }
            if append {
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .map_err(fs_err)?;
                f.write_all(content.as_bytes()).map_err(fs_err)?;
            } else {
                std::fs::write(path, content).map_err(fs_err)?;
            }
            text_ok(json!({ "written": true, "path": path }))
        }
        "fs_list" => {
            let path = req_str(&args, "path")?;
            let mut items = Vec::new();
            for entry in std::fs::read_dir(path).map_err(fs_err)? {
                if let Ok(e) = entry {
                    let meta = e.metadata().ok();
                    items.push(json!({
                        "name": e.file_name().to_string_lossy(),
                        "is_dir": meta.as_ref().map_or(false, |m| m.is_dir()),
                        "size_bytes": meta.as_ref().map_or(0, |m| m.len())
                    }));
                }
            }
            text_ok(json!({ "path": path, "entries": items }))
        }
        "fs_copy" => {
            let src = req_str(&args, "src")?;
            let dst = req_str(&args, "dst")?;
            std::fs::copy(src, dst).map_err(fs_err)?;
            text_ok(json!({ "copied": true, "src": src, "dst": dst }))
        }
        "fs_move" => {
            let src = req_str(&args, "src")?;
            let dst = req_str(&args, "dst")?;
            std::fs::rename(src, dst).map_err(fs_err)?;
            text_ok(json!({ "moved": true, "src": src, "dst": dst }))
        }
        "fs_search" => {
            let root = req_str(&args, "root")?;
            let pattern = req_str(&args, "pattern")?.to_lowercase();
            let limit = args["limit"].as_u64().unwrap_or(50) as usize;
            let mut matches = Vec::new();
            for entry in walkdir::WalkDir::new(root).max_depth(8).into_iter().flatten() {
                if entry.file_name().to_string_lossy().to_lowercase().contains(&pattern) {
                    matches.push(entry.path().to_string_lossy().to_string());
                    if matches.len() >= limit {
                        break;
                    }
                }
            }
            text_ok(json!({ "matches": matches }))
        }
        "fs_zip" => {
            let source = req_str(&args, "source")?;
            let archive_path = req_str(&args, "archive_path")?;
            zip_dir_or_file(Path::new(source), Path::new(archive_path))?;
            text_ok(json!({ "archived": true, "archive_path": archive_path }))
        }
        "fs_unzip" => {
            let archive_path = req_str(&args, "archive_path")?;
            let dest_dir = req_str(&args, "dest_dir")?;
            unzip_archive(Path::new(archive_path), Path::new(dest_dir))?;
            text_ok(json!({ "extracted": true, "dest_dir": dest_dir }))
        }
        "fs_mkdir" => {
            let path = req_str(&args, "path")?;
            std::fs::create_dir_all(path).map_err(fs_err)?;
            text_ok(json!({"created":true,"path":path}))
        }
        "fs_delete" => {
            let path = req_str(&args, "path")?;
            let meta = std::fs::symlink_metadata(path).map_err(fs_err)?;
            if meta.file_type().is_symlink() { return Err(fs_err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Symbolic links are not supported"))); }
            if meta.is_dir() { std::fs::remove_dir(path).map_err(fs_err)?; } else { std::fs::remove_file(path).map_err(fs_err)?; }
            text_ok(json!({"deleted":true,"path":path}))
        }
        "fs_metadata" => {
            let path = req_str(&args, "path")?;
            let meta = std::fs::metadata(path).map_err(fs_err)?;
            text_ok(json!({
                "path": path,
                "is_dir": meta.is_dir(),
                "is_file": meta.is_file(),
                "size_bytes": meta.len(),
                "readonly": meta.permissions().readonly()
            }))
        }
        "cli_discover" => text_ok(json!({ "clis": svc.cli.discover_clis() })),
        "cli_run" => {
            let shell = args["shell"].as_str().unwrap_or("powershell");
            let command = req_str(&args, "command")?;
            let wd = args["working_dir"].as_str();
            let timeout = args["timeout_secs"].as_u64();
            let rec = svc.cli.run_command(shell, command, wd, timeout, None).await?;
            text_ok(serde_json::to_value(rec).unwrap())
        }
        "cli_start" => {
            let shell = args["shell"].as_str().unwrap_or("powershell").to_owned();
            let command = req_str(&args, "command")?.to_owned();
            let wd = args["working_dir"].as_str().map(str::to_owned);
            let timeout = args["timeout_secs"].as_u64();
            let sid = svc.cli.start_command(shell, command, wd, timeout).await;
            text_ok(json!({"session_id":sid}))
        }
        "cli_status" => {
            let sid = req_str(&args, "session_id")?;
            match svc.cli.session(sid) {
                Some(rec) => text_ok(serde_json::to_value(rec).unwrap()),
                None => text_ok(json!({"found":false,"session_id":sid})),
            }
        }
        "cli_cancel" => {
            let sid = req_str(&args, "session_id")?;
            svc.cli.cancel_session(sid)?;
            text_ok(json!({ "cancelled": true, "session_id": sid }))
        }
        "cli_history" => text_ok(json!({ "history": svc.cli.list_history() })),
        "ws_status" => text_ok(serde_json::to_value(svc.workspace.status()).unwrap()),
        "ws_start" => text_ok(serde_json::to_value(svc.workspace.start()?).unwrap()),
        "ws_stop" => text_ok(serde_json::to_value(svc.workspace.stop()).unwrap()),
        "ws_launch" => {
            let cmd = req_str(&args, "command_line")?;
            let wd = args["working_dir"].as_str();
            let pid = svc.workspace.launch_app(cmd, wd)?;
            text_ok(json!({ "pid": pid }))
        }
        "gui_list_windows" => {
            let scope = args["scope"].as_str().unwrap_or("ai");
            let wins = if scope == "user" {
                WorkspaceManager::list_user_windows()
            } else {
                svc.workspace.list_windows()
            };
            text_ok(json!({ "scope": scope, "windows": wins }))
        }
        "gui_screenshot_window" => {
            let hwnd = req_i64(&args, "hwnd")? as isize;
            let label = args["label"].as_str().unwrap_or("window");
            let cap = svc.vision.capture_window(hwnd, label)?;
            Ok(json!({
                "content": [
                    { "type": "image", "data": cap.preview_base64, "mimeType": cap.mime_type },
                    { "type": "text", "text": format!("Captured {} ({}x{}, {} bytes)", label, cap.width, cap.height, cap.size_bytes) }
                ]
            }))
        }
        "gui_uia_inspect" => {
            let hwnd = req_i64(&args, "hwnd")? as isize;
            let max_el = args["max_elements"].as_u64().unwrap_or(50) as usize;
            let els = unydesk_workspace::inspect_window_elements(hwnd, max_el)?;
            text_ok(json!({ "elements": els }))
        }
        "gui_uia_invoke" => {
            let hwnd = req_i64(&args, "hwnd")? as isize;
            let el_name = req_str(&args, "name")?;
            let auth_main = args["user_authorized_main_space"].as_bool().unwrap_or(false);
            if !is_ai_window(&svc.workspace, hwnd) {
                svc.workspace.ensure_main_space_authorized(auth_main)?;
            }
            unydesk_workspace::invoke_element_by_name(hwnd, el_name)?;
            text_ok(json!({ "invoked": true, "name": el_name }))
        }
        "gui_uia_set_value" => {
            let hwnd = req_i64(&args, "hwnd")? as isize;
            let el_name = req_str(&args, "name")?;
            let value = req_str(&args, "value")?;
            let auth_main = args["user_authorized_main_space"].as_bool().unwrap_or(false);
            if !is_ai_window(&svc.workspace, hwnd) {
                svc.workspace.ensure_main_space_authorized(auth_main)?;
            }
            unydesk_workspace::set_element_value_by_name(hwnd, el_name, value)?;
            text_ok(json!({ "set_value": true, "name": el_name }))
        }
        "gui_post_click" => {
            let hwnd = req_i64(&args, "hwnd")? as isize;
            let x = req_i64(&args, "x")? as i32;
            let y = req_i64(&args, "y")? as i32;
            let auth_main = args["user_authorized_main_space"].as_bool().unwrap_or(false);
            if !is_ai_window(&svc.workspace, hwnd) {
                svc.workspace.ensure_main_space_authorized(auth_main)?;
            }
            unydesk_workspace::post_targeted_click(hwnd, x, y)?;
            text_ok(json!({ "queued": true, "delivery_confirmed": false, "hwnd": hwnd as i64, "x": x, "y": y }))
        }
        "gui_post_text" => {
            let hwnd = req_i64(&args, "hwnd")? as isize;
            let text = req_str(&args, "text")?;
            let auth_main = args["user_authorized_main_space"].as_bool().unwrap_or(false);
            if !is_ai_window(&svc.workspace, hwnd) {
                svc.workspace.ensure_main_space_authorized(auth_main)?;
            }
            unydesk_workspace::post_targeted_text(hwnd, text)?;
            text_ok(json!({ "queued": true, "delivery_confirmed": false, "hwnd": hwnd as i64 }))
        }
        "brw_status" => text_ok(serde_json::to_value(svc.browser.status().await).unwrap()),
        "brw_open_tab" => {
            let url = req_str(&args, "url")?;
            let tab = svc.browser.open_tab(url).await?;
            text_ok(serde_json::to_value(tab).unwrap())
        }
        "brw_close_tab" => {
            let tab_id = req_str(&args, "tab_id")?;
            svc.browser.close_tab(tab_id).await?;
            text_ok(json!({ "closed": true, "tab_id": tab_id }))
        }
        "brw_list_tabs" => text_ok(json!({ "tabs": svc.browser.list_tabs().await? })),
        "brw_navigate" => {
            let tab_id = req_str(&args, "tab_id")?;
            let url = req_str(&args, "url")?;
            let res = svc.browser.navigate(tab_id, url).await?;
            text_ok(res)
        }
        "brw_get_dom" => {
            let tab_id = req_str(&args, "tab_id")?;
            let dom = svc.browser.get_dom(tab_id).await?;
            text_ok(json!({ "tab_id": tab_id, "html": dom }))
        }
        "brw_eval_js" => {
            let tab_id = req_str(&args, "tab_id")?;
            let expr = req_str(&args, "expression")?;
            let res = svc.browser.evaluate_js(tab_id, expr).await?;
            text_ok(res)
        }
        "brw_screenshot_tab" => {
            let tab_id = req_str(&args, "tab_id")?;
            let b64 = svc.browser.screenshot_tab(tab_id).await?;
            Ok(json!({
                "content": [{ "type": "image", "data": b64, "mimeType": "image/png" }]
            }))
        }
        "vis_capture_region" => {
            let x = req_i64(&args, "x")? as i32;
            let y = req_i64(&args, "y")? as i32;
            let w = req_i64(&args, "width")? as i32;
            let h = req_i64(&args, "height")? as i32;
            let cap = svc.vision.capture_region(x, y, w, h)?;
            Ok(json!({
                "content": [
                    { "type": "image", "data": cap.preview_base64, "mimeType": cap.mime_type },
                    { "type": "text", "text": format!("Captured region {}x{} ({} bytes)", cap.width, cap.height, cap.size_bytes) }
                ]
            }))
        }
        "vis_ocr_file" => {
            let path = req_str(&args, "path")?;
            let text = svc.vision.ocr_image_file(Path::new(path)).await?;
            text_ok(json!({ "path": path, "text": text }))
        }
        "vis_video_frames" => {
            let path = req_str(&args, "path")?;
            let interval = args["interval_secs"].as_f64().unwrap_or(2.0);
            let max_frames = args["max_frames"].as_u64().unwrap_or(8) as usize;
            let frames = svc.vision.extract_video_frames(Path::new(path), interval, max_frames).await?;
            let mut content: Vec<Value> = frames
                .iter()
                .map(|f| json!({ "type": "image", "data": f.base64_jpeg, "mimeType": "image/jpeg" }))
                .collect();
            content.push(json!({
                "type": "text",
                "text": format!("Extracted {} frames from {}", frames.len(), path)
            }));
            Ok(json!({ "content": content }))
        }
        "vis_media_metadata" => {
            let path = req_str(&args, "path")?;
            let meta = svc.vision.media_metadata(Path::new(path)).await?;
            text_ok(meta)
        }
        "aud_status" => text_ok(serde_json::to_value(svc.audio.status()).unwrap()),
        "aud_capture_loopback" => {
            let dur = args["duration_secs"].as_u64().unwrap_or(5);
            let wav = svc.audio.capture_system_loopback(dur).await?;
            text_ok(json!({ "wav_path": wav }))
        }
        "aud_transcribe_file" => {
            let path = req_str(&args, "path")?;
            let lang = args["language"].as_str();
            let segs = svc.audio.transcribe_file(Path::new(path), lang).await?;
            text_ok(json!({ "segments": segs }))
        }
        _ => Err(UnyError::new(
            ErrorCode::McpToolNotFound,
            Severity::Warning,
            format!("Unknown MCP tool: {name}"),
            format!("Tool '{name}' is not registered"),
            "Client called an unsupported or misspelled tool",
            "Call tools/list to inspect available tools",
            false,
        )),
    }
}

fn is_ai_window(ws: &WorkspaceManager, hwnd: isize) -> bool {
    let root = unydesk_workspace::root_window(hwnd);
    ws.list_windows().iter().any(|w| w.hwnd == hwnd || (root != 0 && w.hwnd == root))
}

fn req_str<'a>(args: &'a Value, key: &str) -> UnyResult<&'a str> {
    args.get(key).and_then(|v| v.as_str()).ok_or_else(|| {
        UnyError::new(
            ErrorCode::McpInvalidParams,
            Severity::Warning,
            format!("Missing required string parameter '{key}'"),
            format!("args={args}"),
            "Invalid tool arguments",
            "Provide all required parameters matching inputSchema",
            false,
        )
    })
}

fn req_i64(args: &Value, key: &str) -> UnyResult<i64> {
    args.get(key).and_then(|v| v.as_i64()).ok_or_else(|| {
        UnyError::new(
            ErrorCode::McpInvalidParams,
            Severity::Warning,
            format!("Missing required integer parameter '{key}'"),
            format!("args={args}"),
            "Invalid tool arguments",
            "Provide integer parameter",
            false,
        )
    })
}

fn fs_err(e: std::io::Error) -> UnyError {
    let code = match e.kind() {
        std::io::ErrorKind::NotFound => ErrorCode::FsNotFound,
        std::io::ErrorKind::PermissionDenied => ErrorCode::FsAccessDenied,
        _ => ErrorCode::FsIoError,
    };
    UnyError::new(
        code,
        Severity::Warning,
        "Filesystem operation failed",
        e.to_string(),
        "Path missing or permission denied",
        "Check path and Windows file permissions",
        false,
    )
}

fn zip_dir_or_file(src: &Path, dst: &Path) -> UnyResult<()> {
    let file = std::fs::File::create(dst).map_err(fs_err)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();

    if src.is_file() {
        let name = src.file_name().unwrap_or_default().to_string_lossy();
        zip.start_file(name, options).map_err(|e| zip_err(e.to_string()))?;
        let data = std::fs::read(src).map_err(fs_err)?;
        std::io::Write::write_all(&mut zip, &data).map_err(fs_err)?;
    } else {
        for entry in walkdir::WalkDir::new(src).into_iter().flatten() {
            let p = entry.path();
            if p.is_file() {
                let rel = p.strip_prefix(src).unwrap_or(p);
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                zip.start_file(rel_str, options).map_err(|e| zip_err(e.to_string()))?;
                let data = std::fs::read(p).map_err(fs_err)?;
                std::io::Write::write_all(&mut zip, &data).map_err(fs_err)?;
            }
        }
    }
    zip.finish().map_err(|e| zip_err(e.to_string()))?;
    Ok(())
}

fn unzip_archive(archive: &Path, dest: &Path) -> UnyResult<()> {
    let file = std::fs::File::open(archive).map_err(fs_err)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| zip_err(e.to_string()))?;
    std::fs::create_dir_all(dest).map_err(fs_err)?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| zip_err(e.to_string()))?;
        let Some(rel) = f.enclosed_name() else { continue };
        let out_path = dest.join(rel);
        if f.is_dir() {
            std::fs::create_dir_all(&out_path).map_err(fs_err)?;
        } else {
            if let Some(p) = out_path.parent() {
                std::fs::create_dir_all(p).map_err(fs_err)?;
            }
            let mut out = std::fs::File::create(&out_path).map_err(fs_err)?;
            std::io::copy(&mut f, &mut out).map_err(fs_err)?;
        }
    }
    Ok(())
}

fn zip_err(msg: String) -> UnyError {
    UnyError::new(
        ErrorCode::FsArchiveFailed,
        Severity::Warning,
        "Archive operation failed",
        msg,
        "Invalid archive or IO failure",
        "Verify archive path and permissions",
        false,
    )
}

pub async fn run_stdio_server(svc: Arc<McpServices>) {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(req) = serde_json::from_str::<JsonRpcRequest>(trimmed) {
            let resp = dispatch_rpc(&svc, req).await;
            if let Ok(out) = serde_json::to_string(&resp) {
                let _ = writeln!(stdout, "{out}");
                let _ = stdout.flush();
            }
        }
    }
}

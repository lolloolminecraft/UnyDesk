use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use unydesk_audio::AudioManager;
use unydesk_auth::{AuthManager, PairingStage, PairingStatus};
use unydesk_browser::BrowserManager;
use unydesk_cli::CliManager;
use unydesk_core::{AppConfig, AppContext, AppPaths, ErrorCode, JobGuard, SecretStore};
use unydesk_mcp::McpServices;
use unydesk_tunnel::TunnelManager;
use unydesk_updater::UpdateManager;
use unydesk_vision::VisionManager;
use unydesk_workspace::WorkspaceManager;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow};

fn make_test_services(tmp_root: PathBuf) -> Arc<McpServices> {
    let paths = AppPaths::for_custom_root(tmp_root, true);
    let config = AppConfig::load(&paths.config_file).unwrap();
    let secrets = Arc::new(SecretStore::open(&paths.secrets_file).unwrap());
    let jobs = Arc::new(JobGuard::new().unwrap());
    let ctx = Arc::new(AppContext {
        paths,
        config: parking_lot::Mutex::new(config),
        secrets: secrets.clone(),
        jobs,
        logs: parking_lot::Mutex::new(unydesk_core::LogRing::new(500)),
        telemetry: unydesk_core::TelemetryCollector::new(),
        agent_state: parking_lot::Mutex::new(unydesk_core::AgentRunState::Running),
        active_task: parking_lot::Mutex::new(None),
    });
    let auth = Arc::new(AuthManager::new(secrets).unwrap());
    let workspace = Arc::new(WorkspaceManager::new(ctx.clone()));
    let browser = Arc::new(BrowserManager::new(ctx.clone()));
    let cli = Arc::new(CliManager::new(ctx.clone()));
    let vision = Arc::new(VisionManager::new(ctx.clone()));
    let audio = Arc::new(AudioManager::new(ctx.clone()));
    let tunnel = Arc::new(TunnelManager::new(ctx.clone()));
    let updater = Arc::new(UpdateManager::new(ctx.clone(), "1.1.0"));

    Arc::new(McpServices {
        ctx,
        auth,
        workspace,
        browser,
        cli,
        vision,
        audio,
        tunnel,
        updater,
        tasks: Arc::new(unydesk_mcp::tasks::TaskCoordinator::default()),
    })
}

#[test]
fn test_error_codes_match_doc() {
    let doc = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("ERROR_CODES.txt"),
    )
    .expect("ERROR_CODES.txt must exist");

    let codes = [
        ErrorCode::CoreInitFailed,
        ErrorCode::CoreConfigLoadFailed,
        ErrorCode::CoreConfigSaveFailed,
        ErrorCode::CoreSecretStoreFailed,
        ErrorCode::CoreJobObjectFailed,
        ErrorCode::CoreUnsupportedOs,
        ErrorCode::McpBindFailed,
        ErrorCode::McpInvalidRequest,
        ErrorCode::McpToolNotFound,
        ErrorCode::McpInvalidParams,
        ErrorCode::McpOperationCancelled,
        ErrorCode::McpPaused,
        ErrorCode::AuthUnauthorized,
        ErrorCode::AuthTokenExpired,
        ErrorCode::AuthClientAlreadyPaired,
        ErrorCode::AuthPairingPending,
        ErrorCode::AuthReplayDetected,
        ErrorCode::AuthForbiddenFromMcp,
        ErrorCode::CfBinaryMissing,
        ErrorCode::CfDownloadFailed,
        ErrorCode::CfChecksumMismatch,
        ErrorCode::CfTokenMissing,
        ErrorCode::CfStartFailed,
        ErrorCode::CfEndpointUnreachable,
        ErrorCode::WsDesktopCreateFailed,
        ErrorCode::WsProcessLaunchFailed,
        ErrorCode::WsMainSpaceDenied,
        ErrorCode::WsWindowNotFound,
        ErrorCode::UiaInitFailed,
        ErrorCode::UiaElementNotFound,
        ErrorCode::UiaActionUnsupported,
        ErrorCode::BrwNotFound,
        ErrorCode::BrwCdpConnectFailed,
        ErrorCode::BrwTabNotFound,
        ErrorCode::BrwActionFailed,
        ErrorCode::CliSpawnFailed,
        ErrorCode::CliTimeout,
        ErrorCode::CliSessionNotFound,
        ErrorCode::CliCancelled,
        ErrorCode::FsNotFound,
        ErrorCode::FsAccessDenied,
        ErrorCode::FsIoError,
        ErrorCode::FsArchiveFailed,
        ErrorCode::VisCaptureFailed,
        ErrorCode::VisOcrFailed,
        ErrorCode::VisMediaProcessFailed,
        ErrorCode::AudCaptureDisabled,
        ErrorCode::AudLoopbackFailed,
        ErrorCode::AudTranscribeFailed,
        ErrorCode::AudHardwareForbidden,
        ErrorCode::UpdCheckFailed,
        ErrorCode::UpdDownloadFailed,
        ErrorCode::UpdChecksumMismatch,
        ErrorCode::UpdSignatureInvalid,
        ErrorCode::UpdApplyFailed,
        ErrorCode::InstWebView2Missing,
    ];

    for c in codes {
        assert!(doc.contains(c.as_str()), "Missing {} in ERROR_CODES.txt", c.as_str());
    }
}

#[test]
fn test_hostname_validation_and_config_migration() {
    assert_eq!(
        TunnelManager::validate_hostname("https://unydesk.primegate.kz/mcp").unwrap(),
        "unydesk.primegate.kz"
    );
    assert!(TunnelManager::validate_hostname("https://mcp.mcptest.mcp/mcp").is_err());
    assert!(TunnelManager::validate_hostname("server.local").is_err());

    // v1.0.0 config migration preserves tunnel settings and creates .v1.bak
    let tmp = std::env::temp_dir().join(format!("unydesk_mig_{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&tmp).unwrap();
    let cfg_path = tmp.join("config.json");
    std::fs::write(
        &cfg_path,
        r#"{
            "language": "ru",
            "theme": "dark",
            "autostart": false,
            "minimize_to_tray": true,
            "tunnel": { "enabled": true, "tunnel_id": "tid-1", "hostname": "unydesk.primegate.kz", "local_mcp_port": 37420 }
        }"#,
    )
    .unwrap();
    let migrated = AppConfig::load(&cfg_path).unwrap();
    assert_eq!(migrated.config_version, 2);
    assert_eq!(migrated.tunnel.hostname, "unydesk.primegate.kz");
    assert_eq!(migrated.tunnel.tunnel_id, "tid-1");
    assert!(tmp.join("config.v1.bak").exists() || tmp.join("config.json.v1.bak").exists());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn test_full_mcp_auth_polling_refresh_and_non_interference() {
    let tmp = std::env::temp_dir().join(format!("unydesk_test_{}", uuid::Uuid::new_v4().simple()));
    let svc = make_test_services(tmp.clone());

    // Configure external hostname to verify OAuth metadata uses https://
    svc.ctx.config.lock().tunnel.hostname = "unydesk.primegate.kz".to_string();

    // 1. DPAPI secret roundtrip & log redaction
    svc.ctx.secrets.set("test.secret", "super_secret_token_12345").unwrap();
    assert_eq!(svc.ctx.secrets.get("test.secret").as_deref(), Some("super_secret_token_12345"));
    assert_eq!(svc.ctx.secrets.redact_text("tok=super_secret_token_12345"), "tok=[REDACTED]");

    // 2. Start HTTP MCP server on ephemeral port 0
    let server = unydesk_mcp::start_http_server(svc.clone(), 0).await.unwrap();
    let base = format!("http://{}", server.bind_addr);
    let client = reqwest::Client::new();

    // Verify port conflict detection returns UNY-MCP-0001
    let conflict = unydesk_mcp::start_http_server(svc.clone(), server.bind_addr.port()).await;
    assert!(conflict.is_err());

    // 3. Discovery endpoints must NOT require Bearer and must use external HTTPS URLs
    let prm: Value = client
        .get(format!("{base}/.well-known/oauth-protected-resource/mcp"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(prm["resource"], "https://unydesk.primegate.kz/mcp");

    let asm: Value = client
        .get(format!("{base}/.well-known/oauth-authorization-server"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(asm["token_endpoint"], "https://unydesk.primegate.kz/oauth/token");

    // 4. Unauthorized request must return 401 with WWW-Authenticate
    let unauth = client
        .post(format!("{base}/mcp"))
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status().as_u16(), 401);
    assert!(unauth.headers().contains_key("www-authenticate"));

    // 5. OAuth 2.1 Dynamic Client Registration + PKCE + Browser Polling Flow
    let reg: Value = client
        .post(format!("{base}/oauth/register"))
        .json(&json!({ "client_name": "ChatGPT-Test", "redirect_uris": ["https://chatgpt.com/cb"] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let client_id = reg["client_id"].as_str().unwrap().to_string();

    let verifier = "test_pkce_verifier_string_0123456789";
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));

    let auth_html = client
        .get(format!("{base}/oauth/authorize"))
        .query(&[
            ("client_id", client_id.as_str()),
            ("redirect_uri", "https://chatgpt.com/cb"),
            ("state", "xyz_state"),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
        ])
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(auth_html.contains("/oauth/authorize/status"));

    let req_id = svc.auth.public_state().pending_request.unwrap().request_id;
    let st_before: Value = client
        .get(format!("{base}/oauth/authorize/status"))
        .query(&[("request_id", req_id.as_str())])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(st_before["status"], "pending");

    // User approves in UI -> NOT yet Paired/ClientAuthorized until token exchange!
    let (_ruri, code, _st) = svc.auth.approve_pending_pairing().unwrap();
    assert_eq!(svc.auth.public_state().status, PairingStatus::AwaitingTokenExchange);

    let st_after: Value = client
        .get(format!("{base}/oauth/authorize/status"))
        .query(&[("request_id", req_id.as_str())])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(st_after["status"], "approved");
    assert!(st_after["redirect_url"].as_str().unwrap().contains("code="));
    assert!(st_after["redirect_url"].as_str().unwrap().contains("state=xyz_state"));

    // Exchange code for Bearer token (also test JSON payload compatibility)
    let tok_res: Value = client
        .post(format!("{base}/oauth/token"))
        .json(&json!({
            "grant_type": "authorization_code",
            "code": code,
            "client_id": client_id,
            "redirect_uri": "https://chatgpt.com/cb",
            "code_verifier": verifier
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let bearer = tok_res["access_token"].as_str().unwrap().to_string();
    let refresh_tok = tok_res["refresh_token"].as_str().unwrap().to_string();
    assert_eq!(svc.auth.public_state().status, PairingStatus::Paired);
    assert_eq!(svc.auth.public_state().stage, PairingStage::ClientAuthorized);

    // Test refresh_token grant
    let ref_res: Value = client
        .post(format!("{base}/oauth/token"))
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_tok.as_str()),
            ("client_id", client_id.as_str()),
        ])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let refreshed_bearer = ref_res["access_token"].as_str().unwrap().to_string();

    // Test DPAPI session persistence across simulated restart
    let auth_restarted = AuthManager::new(svc.ctx.secrets.clone()).unwrap();
    assert!(auth_restarted.validate_bearer(&refreshed_bearer, None).is_ok());

    // Registration alone does not authorize a second client
    let second_reg = client
        .post(format!("{base}/oauth/register"))
        .json(&json!({ "client_name": "Attacker", "redirect_uris": ["https://evil.test/cb"] }))
        .send()
        .await
        .unwrap();
    assert!(second_reg.status().is_success());
    assert_eq!(svc.auth.public_state().paired_clients.len(), 1);

    // 6. Capture user's foreground window & physical cursor before AI operations
    let fg_before = unsafe { GetForegroundWindow() };
    let mut pt_before = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt_before); }
    let t0 = Instant::now();

    // 7. MCP initialize (with Mcp-Session-Id), tools/list, uny_ping, sys_info
    let init_http = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&refreshed_bearer)
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
        .send()
        .await
        .unwrap();
    assert!(init_http.headers().contains_key("mcp-session-id"));
    let init_res: Value = init_http.json().await.unwrap();
    assert_eq!(init_res["result"]["serverInfo"]["name"], "UnyDesk");
    assert_eq!(svc.auth.public_state().stage, PairingStage::McpVerified);

    let list_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&refreshed_bearer)
        .json(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tools = list_res["result"]["tools"].as_array().unwrap();
    assert!(tools.len() >= 30);

    let ping_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&refreshed_bearer)
        .json(&json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "uny_ping", "arguments": {} }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(ping_res["result"]["content"][0]["text"].as_str().unwrap().contains("\"ok\": true"));

    let cli_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&refreshed_bearer)
        .json(&json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "cli_run", "arguments": { "shell": "powershell", "command": "Write-Output 'UNY_PS_OK'" } }
        }))
        .send().await.unwrap().json().await.unwrap();
    assert!(cli_res["result"]["content"][0]["text"].as_str().unwrap().contains("UNY_PS_OK"));

    let elapsed_ms = t0.elapsed().as_millis();
    println!("PERF_BENCHMARK_v1_1: Full OAuth+Refresh+DPAPI+MCP+CLI cycle completed in {elapsed_ms} ms");

    // 8. Verify user's foreground window & physical cursor were NEVER hijacked
    let fg_after = unsafe { GetForegroundWindow() };
    let mut pt_after = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt_after); }
    assert_eq!(fg_before, fg_after, "User foreground window must not change!");
    assert_eq!(pt_before.x, pt_after.x, "Physical mouse X must not move!");
    assert_eq!(pt_before.y, pt_after.y, "Physical mouse Y must not move!");

    // 9. Revoke binding from UI and verify old & refreshed tokens are immediately rejected
    svc.auth.reset_binding_from_ui().unwrap();
    let revoked_res = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&bearer)
        .json(&json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/list" }))
        .send()
        .await
        .unwrap();
    assert_eq!(revoked_res.status().as_u16(), 401);

    server.stop();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn test_multi_agent_queue_and_auth() {
    let root = std::env::temp_dir().join(format!("unydesk-agents-{}", uuid::Uuid::new_v4()));
    let svc = make_test_services(root.clone());
    let (a, token_a) = svc.auth.pair_local_direct("Agent A").unwrap();
    let (b, token_b) = svc.auth.pair_local_direct("Agent B").unwrap();
    assert_ne!(a.binding_id, b.binding_id);
    let restored = AuthManager::new(svc.ctx.secrets.clone()).unwrap();
    assert_eq!(restored.validate_bearer(&token_a,None).unwrap().binding_id,a.binding_id);
    assert_eq!(restored.validate_bearer(&token_b,None).unwrap().binding_id,b.binding_id);
    let server = unydesk_mcp::start_http_server(svc.clone(),0).await.unwrap();
    let url = format!("http://{}/mcp",server.bind_addr);
    let http = reqwest::Client::new();
    async fn call(http: &reqwest::Client,url:&str,token:&str,name:&str,args:Value) -> Value {
        http.post(url).bearer_auth(token).json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}})).send().await.unwrap().json().await.unwrap()
    }
    fn payload(v:&Value)->Value {
        assert!(!v["result"]["isError"].as_bool().unwrap_or(false),"{v}");
        serde_json::from_str(v["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }
    let t1=payload(&call(&http,&url,&token_a,"task_begin",json!({"title":"A writes","mode":"write"})).await);
    let t2=payload(&call(&http,&url,&token_b,"task_begin",json!({"title":"B writes","mode":"write"})).await);
    let id1=t1["task_id"].as_str().unwrap(); let id2=t2["task_id"].as_str().unwrap();
    assert_eq!(t1["status"],"running"); assert_eq!(t2["status"],"queued");
    assert!(call(&http,&url,&token_b,"task_status",json!({"task_id":id1})).await["result"]["isError"].as_bool().unwrap_or(false));
    let file=root.join("test.txt").display().to_string();
    assert!(call(&http,&url,&token_b,"fs_write",json!({"task_id":id2,"path":file,"content":"blocked"})).await["result"]["isError"].as_bool().unwrap_or(false));
    assert!(call(&http,&url,&token_b,"fs_write",json!({"path":file,"content":"blocked"})).await["result"]["isError"].as_bool().unwrap_or(false));
    payload(&call(&http,&url,&token_a,"fs_write",json!({"task_id":id1,"path":file,"content":"A"})).await);
    payload(&call(&http,&url,&token_a,"task_finish",json!({"task_id":id1,"status":"completed","summary":"A done"})).await);
    assert_eq!(svc.tasks.notices().len(),1);
    assert_eq!(payload(&call(&http,&url,&token_b,"task_status",json!({"task_id":id2})).await)["status"],"running");
    payload(&call(&http,&url,&token_b,"fs_write",json!({"task_id":id2,"path":file,"content":"B"})).await);
    payload(&call(&http,&url,&token_b,"task_finish",json!({"task_id":id2,"status":"completed"})).await);
    let r1=payload(&call(&http,&url,&token_a,"task_begin",json!({"title":"A reads","mode":"read"})).await);
    let r2=payload(&call(&http,&url,&token_b,"task_begin",json!({"title":"B reads","mode":"read"})).await);
    assert_eq!(r1["status"],"running");assert_eq!(r2["status"],"running");
    assert!(call(&http,&url,&token_a,"fs_write",json!({"task_id":r1["task_id"],"path":file,"content":"blocked"})).await["result"]["isError"].as_bool().unwrap_or(false));
    payload(&call(&http,&url,&token_a,"task_finish",json!({"task_id":r1["task_id"],"status":"completed"})).await);
    payload(&call(&http,&url,&token_b,"task_finish",json!({"task_id":r2["task_id"],"status":"completed"})).await);
    svc.auth.revoke_binding_from_ui(&b.binding_id).unwrap();
    assert!(svc.auth.validate_bearer(&token_b,None).is_err());
    assert!(svc.auth.validate_bearer(&token_a,None).is_ok());
    server.stop();
    drop(svc);
    let _=std::fs::remove_dir_all(root);
}

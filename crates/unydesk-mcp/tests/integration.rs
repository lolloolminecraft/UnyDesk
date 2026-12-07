use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use unydesk_audio::AudioManager;
use unydesk_auth::AuthManager;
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
    let updater = Arc::new(UpdateManager::new(ctx.clone(), "1.0.0"));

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

#[tokio::test]
async fn test_full_mcp_auth_and_non_interference_acceptance() {
    let tmp = std::env::temp_dir().join(format!("unydesk_test_{}", uuid::Uuid::new_v4().simple()));
    let svc = make_test_services(tmp.clone());

    // 1. DPAPI secret roundtrip & log redaction
    svc.ctx.secrets.set("test.secret", "super_secret_token_12345").unwrap();
    assert_eq!(svc.ctx.secrets.get("test.secret").as_deref(), Some("super_secret_token_12345"));
    assert_eq!(svc.ctx.secrets.redact_text("tok=super_secret_token_12345"), "tok=[REDACTED]");

    // 2. Start HTTP MCP server on ephemeral port 0
    let server = unydesk_mcp::start_http_server(svc.clone(), 0).await.unwrap();
    let base = format!("http://{}", server.bind_addr);
    let client = reqwest::Client::new();

    // 3. Unauthorized request must be rejected with 401
    let unauth = client
        .post(format!("{base}/mcp"))
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status().as_u16(), 401);

    // 4. OAuth 2.1 Dynamic Client Registration + PKCE flow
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

    let _auth_res = client
        .get(format!("{base}/oauth/authorize"))
        .query(&[
            ("client_id", client_id.as_str()),
            ("redirect_uri", "https://chatgpt.com/cb"),
            ("state", "xyz"),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
        ])
        .send()
        .await
        .unwrap();

    // User approves in UI
    let (_ruri, code, _st) = svc.auth.approve_pending_pairing().unwrap();

    // Exchange code for Bearer token
    let tok_res: Value = client
        .post(format!("{base}/oauth/token"))
        .form(&[
            ("code", code.as_str()),
            ("client_id", client_id.as_str()),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let bearer = tok_res["access_token"].as_str().unwrap().to_string();

    // Second client registration must be rejected (Single Trusted Client)
    let second_reg = client
        .post(format!("{base}/oauth/register"))
        .json(&json!({ "client_name": "Attacker", "redirect_uris": ["https://evil.test/cb"] }))
        .send()
        .await
        .unwrap();
    assert_eq!(second_reg.status().as_u16(), 409);

    // 5. Capture user's foreground window & physical cursor before AI operations
    let fg_before = unsafe { GetForegroundWindow() };
    let mut pt_before = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt_before); }

    let t0 = Instant::now();

    // 6. MCP initialize & tools/list
    let init_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&bearer)
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(init_res["result"]["serverInfo"]["name"], "UnyDesk");

    let list_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&bearer)
        .json(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tools = list_res["result"]["tools"].as_array().unwrap();
    assert!(tools.len() >= 30);
    // Verify architectural ban: no camera or microphone tools
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        assert!(!name.contains("camera") && !name.contains("mic"), "Forbidden tool: {name}");
    }

    // 7. Execute Filesystem, PowerShell CLI, Workspace, and Audio status tools
    let test_file = tmp.join("hello.txt");
    let _: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&bearer)
        .json(&json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "fs_write", "arguments": { "path": test_file.to_string_lossy(), "content": "UnyDesk OK" } }
        }))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(std::fs::read_to_string(&test_file).unwrap(), "UnyDesk OK");

    let cli_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&bearer)
        .json(&json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "cli_run", "arguments": { "shell": "powershell", "command": "Write-Output 'UNY_PS_OK'" } }
        }))
        .send().await.unwrap().json().await.unwrap();
    let cli_txt = cli_res["result"]["content"][0]["text"].as_str().unwrap();
    assert!(cli_txt.contains("UNY_PS_OK"), "CLI output: {cli_txt}");

    let ws_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&bearer)
        .json(&json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": { "name": "ws_start", "arguments": {} }
        }))
        .send().await.unwrap().json().await.unwrap();
    assert!(ws_res["result"]["content"][0]["text"].as_str().unwrap().contains("UnyDesk_AI_Workspace"));

    // Main-space interaction without explicit user authorization must be denied
    let deny_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&bearer)
        .json(&json!({
            "jsonrpc": "2.0", "id": 6, "method": "tools/call",
            "params": { "name": "gui_post_click", "arguments": { "hwnd": 12345, "x": 10, "y": 10, "user_authorized_main_space": false } }
        }))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(deny_res["result"]["isError"], true);
    assert!(deny_res["result"]["content"][0]["text"].as_str().unwrap().contains("UNY-WS-0003"));

    let elapsed_ms = t0.elapsed().as_millis();
    println!("PERF_BENCHMARK: Full MCP + OAuth + FS + PowerShell + Workspace cycle completed in {elapsed_ms} ms");

    // 8. Verify user's foreground window & physical cursor were NEVER hijacked
    let fg_after = unsafe { GetForegroundWindow() };
    let mut pt_after = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt_after); }
    assert_eq!(fg_before, fg_after, "User foreground window must not change!");
    assert_eq!(pt_before.x, pt_after.x, "Physical mouse X must not move!");
    assert_eq!(pt_before.y, pt_after.y, "Physical mouse Y must not move!");

    // 9. Revoke binding from UI and verify old token is immediately rejected
    svc.auth.reset_binding_from_ui().unwrap();
    let revoked_res = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&bearer)
        .json(&json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/list" }))
        .send()
        .await
        .unwrap();
    assert_eq!(revoked_res.status().as_u16(), 401);

    svc.workspace.stop();
    server.stop();
    let _ = std::fs::remove_dir_all(&tmp);
}

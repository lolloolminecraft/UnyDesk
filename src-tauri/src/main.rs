#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use parking_lot::Mutex;
use serde::Serialize;
use std::sync::Arc;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    Manager, State,
};
use unydesk_audio::{AudioManager, AudioStatus};
use unydesk_auth::{AuthManager, AuthPublicState};
use unydesk_browser::{BrowserManager, BrowserStatus};
use unydesk_cli::{CliManager, CliSessionRecord, DiscoveredCli};
use unydesk_core::{AgentRunState, AppConfig, AppContext, LogEntry, SystemMetrics};
use unydesk_mcp::{McpServerHandle, McpServices};
use unydesk_tunnel::{TunnelManager, TunnelStatus};
use unydesk_updater::{ReleaseInfo, UpdateManager, UpdateStatus};
use unydesk_vision::{VisionCaptureRecord, VisionManager};
use unydesk_workspace::{WindowInfo, WorkspaceManager, WorkspaceStatus};

struct AppState {
    services: Arc<McpServices>,
    mcp_handle: Mutex<Option<McpServerHandle>>,
}

impl AppState {
    fn shutdown_all(&self) {
        self.services.ctx.log("info", "CORE", "Full shutdown initiated", None);
        *self.services.ctx.agent_state.lock() = AgentRunState::Stopped;
        if let Some(h) = self.mcp_handle.lock().take() {
            h.stop();
        }
        self.services.tunnel.stop();
        self.services.browser.stop_ai_browser();
        self.services.workspace.stop();
        self.services.audio.stop_loopback_capture();
    }
}

#[derive(Serialize)]
struct DashboardState {
    version: String,
    is_portable: bool,
    agent_state: AgentRunState,
    active_task: Option<String>,
    mcp_running: bool,
    mcp_port: u16,
    tunnel: TunnelStatus,
    auth: AuthPublicState,
    workspace: WorkspaceStatus,
    audio: AudioStatus,
    metrics: SystemMetrics,
}

#[tauri::command]
fn get_dashboard_state(state: State<Arc<AppState>>) -> DashboardState {
    let svc = &state.services;
    let mcp_running = state.mcp_handle.lock().is_some();
    let mcp_port = svc.ctx.config.lock().tunnel.local_mcp_port;
    DashboardState {
        version: env!("CARGO_PKG_VERSION").to_string(),
        is_portable: svc.ctx.paths.is_portable,
        agent_state: *svc.ctx.agent_state.lock(),
        active_task: svc.ctx.active_task.lock().clone(),
        mcp_running,
        mcp_port,
        tunnel: svc.tunnel.status(),
        auth: svc.auth.public_state(),
        workspace: svc.workspace.status(),
        audio: svc.audio.status(),
        metrics: svc.ctx.telemetry.snapshot(),
    }
}

#[tauri::command]
fn set_agent_state(state: State<Arc<AppState>>, new_state: AgentRunState) -> AgentRunState {
    *state.services.ctx.agent_state.lock() = new_state;
    state
        .services
        .ctx
        .log("info", "CORE", format!("Agent state changed to {new_state:?}"), None);
    new_state
}

#[tauri::command]
async fn start_mcp_server(state: State<'_, Arc<AppState>>) -> Result<u16, String> {
    if let Some(h) = state.mcp_handle.lock().as_ref() {
        return Ok(h.bind_addr.port());
    }
    let port = state.services.ctx.config.lock().tunnel.local_mcp_port;
    let handle = unydesk_mcp::start_http_server(state.services.clone(), port)
        .await
        .map_err(|e| e.to_string())?;
    let actual_port = handle.bind_addr.port();
    *state.mcp_handle.lock() = Some(handle);
    Ok(actual_port)
}

#[tauri::command]
fn stop_mcp_server(state: State<Arc<AppState>>) {
    if let Some(h) = state.mcp_handle.lock().take() {
        h.stop();
        state.services.ctx.log("info", "MCP", "MCP HTTP server stopped", None);
    }
}

#[tauri::command]
fn configure_tunnel(
    state: State<Arc<AppState>>,
    tunnel_id: String,
    hostname: String,
    token: Option<String>,
) -> Result<TunnelStatus, String> {
    state
        .services
        .tunnel
        .save_tunnel_credentials(&tunnel_id, &hostname, token.as_deref())
        .map_err(|e| e.to_string())?;
    Ok(state.services.tunnel.status())
}

#[tauri::command]
async fn download_cloudflared(state: State<'_, Arc<AppState>>) -> Result<TunnelStatus, String> {
    state
        .services
        .tunnel
        .download_official_cloudflared()
        .await
        .map_err(|e| e.to_string())?;
    Ok(state.services.tunnel.status())
}

#[tauri::command]
async fn start_tunnel(state: State<'_, Arc<AppState>>) -> Result<TunnelStatus, String> {
    // Ensure local MCP server is running before starting tunnel
    if state.mcp_handle.lock().is_none() {
        let port = state.services.ctx.config.lock().tunnel.local_mcp_port;
        let handle = unydesk_mcp::start_http_server(state.services.clone(), port)
            .await
            .map_err(|e| e.to_string())?;
        *state.mcp_handle.lock() = Some(handle);
    }
    state
        .services
        .tunnel
        .start()
        .await
        .map_err(|e| e.to_string())?;
    Ok(state.services.tunnel.status())
}

#[tauri::command]
fn stop_tunnel(state: State<Arc<AppState>>) -> TunnelStatus {
    state.services.tunnel.stop();
    state.services.tunnel.status()
}

#[tauri::command]
async fn verify_tunnel(state: State<'_, Arc<AppState>>) -> Result<bool, String> {
    state
        .services
        .tunnel
        .verify_endpoint()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn approve_pairing(state: State<Arc<AppState>>) -> Result<AuthPublicState, String> {
    state
        .services
        .auth
        .approve_pending_pairing()
        .map_err(|e| e.to_string())?;
    state.services.ctx.log("info", "AUTH", "User approved client pairing", None);
    Ok(state.services.auth.public_state())
}

#[tauri::command]
fn pair_direct(state: State<Arc<AppState>>, client_name: String) -> Result<serde_json::Value, String> {
    let (client, token) = state
        .services
        .auth
        .pair_local_direct(&client_name)
        .map_err(|e| e.to_string())?;
    state.services.ctx.log("info", "AUTH", format!("Direct pairing created for {}", client.client_name), None);
    Ok(serde_json::json!({
        "client": client,
        "access_token": token
    }))
}

#[tauri::command]
fn reset_binding(state: State<Arc<AppState>>) -> Result<AuthPublicState, String> {
    state
        .services
        .auth
        .reset_binding_from_ui()
        .map_err(|e| e.to_string())?;
    state
        .services
        .ctx
        .log("warn", "AUTH", "Trusted binding deleted and all tokens revoked by user", None);
    Ok(state.services.auth.public_state())
}

#[tauri::command]
fn ws_start(state: State<Arc<AppState>>) -> Result<WorkspaceStatus, String> {
    state.services.workspace.start().map_err(|e| e.to_string())
}

#[tauri::command]
fn ws_stop(state: State<Arc<AppState>>) -> WorkspaceStatus {
    state.services.workspace.stop()
}

#[tauri::command]
fn ws_launch_app(state: State<Arc<AppState>>, command_line: String) -> Result<u32, String> {
    state
        .services
        .workspace
        .launch_app(&command_line, None)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn ws_list_windows(state: State<Arc<AppState>>) -> Vec<WindowInfo> {
    state.services.workspace.list_windows()
}

#[tauri::command]
fn ws_capture_window(state: State<Arc<AppState>>, hwnd: isize, label: String) -> Result<VisionCaptureRecord, String> {
    state
        .services
        .vision
        .capture_window(hwnd, &label)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn vision_history(state: State<Arc<AppState>>) -> Vec<VisionCaptureRecord> {
    state.services.vision.history()
}

#[tauri::command]
async fn browser_status(state: State<'_, Arc<AppState>>) -> Result<BrowserStatus, String> {
    Ok(state.services.browser.status().await)
}

#[tauri::command]
async fn browser_start(state: State<'_, Arc<AppState>>, headless: bool) -> Result<BrowserStatus, String> {
    state
        .services
        .browser
        .ensure_ai_browser_running(headless)
        .await
        .map_err(|e| e.to_string())?;
    Ok(state.services.browser.status().await)
}

#[tauri::command]
async fn browser_stop(state: State<'_, Arc<AppState>>) -> Result<BrowserStatus, String> {
    state.services.browser.stop_ai_browser();
    Ok(state.services.browser.status().await)
}

#[tauri::command]
async fn browser_open_tab(state: State<'_, Arc<AppState>>, url: String) -> Result<BrowserStatus, String> {
    state
        .services
        .browser
        .open_tab(&url)
        .await
        .map_err(|e| e.to_string())?;
    Ok(state.services.browser.status().await)
}

#[tauri::command]
async fn browser_close_tab(state: State<'_, Arc<AppState>>, tab_id: String) -> Result<BrowserStatus, String> {
    state
        .services
        .browser
        .close_tab(&tab_id)
        .await
        .map_err(|e| e.to_string())?;
    Ok(state.services.browser.status().await)
}

#[tauri::command]
fn cli_discover(state: State<Arc<AppState>>) -> Vec<DiscoveredCli> {
    state.services.cli.discover_clis()
}

#[tauri::command]
async fn cli_run(
    state: State<'_, Arc<AppState>>,
    shell: String,
    command: String,
    working_dir: Option<String>,
) -> Result<CliSessionRecord, String> {
    state
        .services
        .cli
        .run_command(&shell, &command, working_dir.as_deref(), None, None)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cli_cancel(state: State<Arc<AppState>>, session_id: String) -> Result<(), String> {
    state
        .services
        .cli
        .cancel_session(&session_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cli_history(state: State<Arc<AppState>>) -> Vec<CliSessionRecord> {
    state.services.cli.list_history()
}

#[tauri::command]
fn get_logs(state: State<Arc<AppState>>, category: Option<String>, limit: Option<usize>) -> Vec<LogEntry> {
    state
        .services
        .ctx
        .logs
        .lock()
        .list(category.as_deref(), limit.unwrap_or(200))
}

#[tauri::command]
fn export_logs(state: State<Arc<AppState>>, path: String) -> Result<(), String> {
    let entries = state.services.ctx.logs.lock().list(None, 2000);
    let json = serde_json::to_string_pretty(&entries).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_system_audio(state: State<Arc<AppState>>, enabled: bool) -> Result<AudioStatus, String> {
    state
        .services
        .audio
        .set_system_audio_enabled(enabled)
        .map_err(|e| e.to_string())?;
    Ok(state.services.audio.status())
}

#[tauri::command]
fn update_status(state: State<Arc<AppState>>) -> UpdateStatus {
    state.services.updater.status()
}

#[tauri::command]
async fn check_updates(state: State<'_, Arc<AppState>>) -> Result<Option<ReleaseInfo>, String> {
    state
        .services
        .updater
        .check_for_updates()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn rollback_update(state: State<Arc<AppState>>) -> Result<(), String> {
    state
        .services
        .updater
        .rollback_to_backup()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_config(state: State<Arc<AppState>>) -> AppConfig {
    state.services.ctx.config.lock().clone()
}

#[tauri::command]
fn save_config(state: State<Arc<AppState>>, config: AppConfig) -> Result<AppConfig, String> {
    config
        .save(&state.services.ctx.paths.config_file)
        .map_err(|e| e.to_string())?;
    *state.services.ctx.config.lock() = config.clone();
    state.services.ctx.log("info", "CORE", "Configuration updated", None);
    Ok(config)
}

#[tauri::command]
fn quit_app_completely(app: tauri::AppHandle, state: State<Arc<AppState>>) {
    state.shutdown_all();
    app.exit(0);
}

fn build_services() -> Arc<McpServices> {
    let ctx = AppContext::init(false).expect("Failed to initialize UnyDesk core");
    let auth = Arc::new(AuthManager::new(ctx.secrets.clone()).expect("Failed to init AuthManager"));
    let workspace = Arc::new(WorkspaceManager::new(ctx.clone()));
    let browser = Arc::new(BrowserManager::new(ctx.clone()));
    let cli = Arc::new(CliManager::new(ctx.clone()));
    let vision = Arc::new(VisionManager::new(ctx.clone()));
    let audio = Arc::new(AudioManager::new(ctx.clone()));
    let tunnel = Arc::new(TunnelManager::new(ctx.clone()));
    let updater = Arc::new(UpdateManager::new(ctx.clone(), env!("CARGO_PKG_VERSION")));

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

fn main() {
    let services = build_services();

    // Headless STDIO MCP mode for local CLI/agent invocation
    if std::env::args().any(|a| a == "--stdio") {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(unydesk_mcp::run_stdio_server(services));
        return;
    }

    let app_state = Arc::new(AppState {
        services: services.clone(),
        mcp_handle: Mutex::new(None),
    });

    // Auto-start local MCP HTTP server on launch
    let init_state = app_state.clone();
    tauri::async_runtime::spawn(async move {
        let port = init_state.services.ctx.config.lock().tunnel.local_mcp_port;
        if let Ok(h) = unydesk_mcp::start_http_server(init_state.services.clone(), port).await {
            *init_state.mcp_handle.lock() = Some(h);
        }
    });

    let state_for_exit = app_state.clone();
    tauri::Builder::default()
        .manage(app_state)
        .setup(|app| {
            let show_i = MenuItem::with_id(app, "show", "Open UnyDesk", true, None::<&str>)?;
            let pause_i = MenuItem::with_id(app, "pause", "Pause / Resume AI", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit Completely", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &pause_i, &quit_i])?;

            let _tray = TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "pause" => {
                        let st = app.state::<Arc<AppState>>();
                        let mut cur = st.services.ctx.agent_state.lock();
                        *cur = if *cur == AgentRunState::Running {
                            AgentRunState::Paused
                        } else {
                            AgentRunState::Running
                        };
                    }
                    "quit" => {
                        let st = app.state::<Arc<AppState>>();
                        st.shutdown_all();
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                })
                .build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let st = window.state::<Arc<AppState>>();
                if st.services.ctx.config.lock().minimize_to_tray {
                    let _ = window.hide();
                    api.prevent_close();
                } else {
                    st.shutdown_all();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_dashboard_state,
            set_agent_state,
            start_mcp_server,
            stop_mcp_server,
            configure_tunnel,
            download_cloudflared,
            start_tunnel,
            stop_tunnel,
            verify_tunnel,
            approve_pairing,
            pair_direct,
            reset_binding,
            ws_start,
            ws_stop,
            ws_launch_app,
            ws_list_windows,
            ws_capture_window,
            vision_history,
            browser_status,
            browser_start,
            browser_stop,
            browser_open_tab,
            browser_close_tab,
            cli_discover,
            cli_run,
            cli_cancel,
            cli_history,
            get_logs,
            export_logs,
            set_system_audio,
            update_status,
            check_updates,
            rollback_update,
            get_config,
            save_config,
            quit_app_completely,
        ])
        .build(tauri::generate_context!())
        .expect("error while building UnyDesk")
        .run(move |_app, event| {
            if let tauri::RunEvent::Exit = event {
                state_for_exit.shutdown_all();
            }
        });
}

pub mod desktop;
pub mod overlay;
pub mod uia;

pub use desktop::{
    AI_DESKTOP_NAME, IsolatedDesktop, WindowInfo, capture_window_png, post_targeted_click,
    post_targeted_text, root_window,
};
pub use overlay::{MainSpaceBannerState, OverlayController, VirtualCursorState};
pub use uia::{
    UiElementInfo, inspect_window_elements, invoke_element_by_name, set_element_value_by_name,
};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use unydesk_core::{AppContext, ErrorCode, Severity, UnyError, UnyResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceStatus {
    pub active: bool,
    pub desktop_name: String,
    pub window_count: usize,
    pub launched_pids: Vec<u32>,
    pub main_space_overlay: MainSpaceBannerState,
    pub virtual_cursor: VirtualCursorState,
}

pub struct WorkspaceManager {
    ctx: Arc<AppContext>,
    desktop: Mutex<Option<IsolatedDesktop>>,
    launched_pids: Mutex<Vec<u32>>,
    pub overlay: OverlayController,
}

impl WorkspaceManager {
    pub fn new(ctx: Arc<AppContext>) -> Self {
        Self {
            ctx,
            desktop: Mutex::new(None),
            launched_pids: Mutex::new(Vec::new()),
            overlay: OverlayController::new(),
        }
    }

    pub fn start(&self) -> UnyResult<WorkspaceStatus> {
        let mut guard = self.desktop.lock();
        if guard.is_none() {
            let desk = IsolatedDesktop::open_or_create(AI_DESKTOP_NAME)?;
            self.ctx
                .log("info", "WS", format!("Isolated AI desktop '{}' ready", desk.name()), None);
            *guard = Some(desk);
        }
        drop(guard);
        Ok(self.status())
    }

    pub fn stop(&self) -> WorkspaceStatus {
        *self.desktop.lock() = None;
        self.launched_pids.lock().clear();
        self.overlay.hide_main_space_overlay();
        self.ctx.log("info", "WS", "Isolated AI workspace stopped", None);
        self.status()
    }

    pub fn launch_app(&self, command_line: &str, working_dir: Option<&str>) -> UnyResult<u32> {
        let mut guard = self.desktop.lock();
        if guard.is_none() {
            *guard = Some(IsolatedDesktop::open_or_create(AI_DESKTOP_NAME)?);
        }
        let desk = guard.as_ref().unwrap();
        let pid = desk.launch_process(command_line, working_dir, &self.ctx.jobs)?;
        self.launched_pids.lock().push(pid);
        self.ctx.log(
            "info",
            "WS",
            format!("Launched process pid={pid} in AI workspace"),
            Some(command_line.to_string()),
        );
        Ok(pid)
    }

    pub fn list_windows(&self) -> Vec<WindowInfo> {
        let guard = self.desktop.lock();
        match guard.as_ref() {
            Some(d) => d.list_windows(),
            None => Vec::new(),
        }
    }

    /// Lists windows on the user's primary desktop (for explicit read-only inspection or
    /// user-authorized targeted interaction).
    pub fn list_user_windows() -> Vec<WindowInfo> {
        // Open current Default desktop read-only
        match IsolatedDesktop::open_or_create("Default") {
            Ok(d) => d.list_windows(),
            Err(_) => Vec::new(),
        }
    }

    pub fn ensure_main_space_authorized(&self, explicit_user_permission: bool) -> UnyResult<()> {
        let allowed_cfg = self.ctx.config.lock().main_space_mode_allowed;
        if !explicit_user_permission && !allowed_cfg {
            return Err(UnyError::new(
                ErrorCode::WsMainSpaceDenied,
                Severity::Warning,
                "Main user workspace access denied",
                "AI attempted main-space interaction without explicit user authorization",
                "Default isolation policy protects user focus, mouse, and keyboard",
                "Use CLI, API, CDP, UIA, or AI Workspace instead, or ask the user to authorize this specific action",
                false,
            ));
        }
        Ok(())
    }

    pub fn status(&self) -> WorkspaceStatus {
        let guard = self.desktop.lock();
        let (active, window_count) = match guard.as_ref() {
            Some(d) => (true, d.list_windows().len()),
            None => (false, 0),
        };
        WorkspaceStatus {
            active,
            desktop_name: AI_DESKTOP_NAME.to_string(),
            window_count,
            launched_pids: self.launched_pids.lock().clone(),
            main_space_overlay: self.overlay.banner.lock().clone(),
            virtual_cursor: self.overlay.cursor.lock().clone(),
        }
    }
}

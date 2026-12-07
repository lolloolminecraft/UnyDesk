use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Represents the virtual blue AI cursor state and main-space non-focus-stealing banner state.
/// In Windows, there is a single physical system cursor; UnyDesk renders a distinct blue virtual
/// pointer overlay (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) only when the user
/// explicitly authorizes an action in the main user space, while background automation uses
/// targeted PostMessage / UIA / CDP without moving the physical mouse.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VirtualCursorState {
    pub visible_in_main_space: bool,
    pub x: i32,
    pub y: i32,
    pub target_label: Option<String>,
    pub color_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MainSpaceBannerState {
    pub active: bool,
    pub task: String,
    pub app_name: String,
    pub target_window: String,
    pub action: String,
    pub status: String,
}

pub struct OverlayController {
    pub cursor: Mutex<VirtualCursorState>,
    pub banner: Mutex<MainSpaceBannerState>,
    pub stop_requested: Arc<AtomicBool>,
}

impl OverlayController {
    pub fn new() -> Self {
        Self {
            cursor: Mutex::new(VirtualCursorState {
                visible_in_main_space: false,
                x: 0,
                y: 0,
                target_label: None,
                color_hex: "#2563EB".to_string(),
            }),
            banner: Mutex::new(MainSpaceBannerState {
                active: false,
                task: String::new(),
                app_name: String::new(),
                target_window: String::new(),
                action: String::new(),
                status: "idle".to_string(),
            }),
            stop_requested: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn show_main_space_action(
        &self,
        x: i32,
        y: i32,
        task: &str,
        app_name: &str,
        target_window: &str,
        action: &str,
    ) {
        self.stop_requested.store(false, Ordering::SeqCst);
        {
            let mut c = self.cursor.lock();
            c.visible_in_main_space = true;
            c.x = x;
            c.y = y;
            c.target_label = Some(action.to_string());
        }
        {
            let mut b = self.banner.lock();
            b.active = true;
            b.task = task.to_string();
            b.app_name = app_name.to_string();
            b.target_window = target_window.to_string();
            b.action = action.to_string();
            b.status = "running".to_string();
        }
    }

    pub fn hide_main_space_overlay(&self) {
        self.cursor.lock().visible_in_main_space = false;
        let mut b = self.banner.lock();
        b.active = false;
        b.status = "idle".to_string();
    }

    pub fn request_stop(&self) {
        self.stop_requested.store(true, Ordering::SeqCst);
        self.hide_main_space_overlay();
    }
}

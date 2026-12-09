use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::Arc;
use unydesk_core::{ErrorCode, JobGuard, Severity, UnyError, UnyResult};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject, MapWindowPoints,
};
use windows::Win32::Storage::Xps::PrintWindow;
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, EnumDesktopWindows, OpenDesktopW, DESKTOP_CONTROL_FLAGS, HDESK,
};
use windows::Win32::System::Threading::{
    CREATE_NEW_CONSOLE, CreateProcessW, PROCESS_INFORMATION, STARTF_USESHOWWINDOW, STARTUPINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    IsWindowVisible, IsWindow, IsChild, ChildWindowFromPointEx, CWP_SKIPDISABLED, CWP_SKIPINVISIBLE, CWP_SKIPTRANSPARENT, GetClientRect, GetGUIThreadInfo, GUITHREADINFO, GetAncestor, GA_ROOT, PostMessageW, PW_RENDERFULLCONTENT, SW_SHOWNORMAL,
    WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
};

pub const AI_DESKTOP_NAME: &str = "UnyDesk_AI_Workspace";

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub visible: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub struct IsolatedDesktop {
    name: String,
    hdesk: HDESK,
}

unsafe impl Send for IsolatedDesktop {}
unsafe impl Sync for IsolatedDesktop {}

impl IsolatedDesktop {
    pub fn open_or_create(name: &str) -> UnyResult<Self> {
        let wide = to_wide(name);
        unsafe {
            let access = 0x01FFu32; // DESKTOP_ALL_ACCESS
            let hdesk = match OpenDesktopW(PCWSTR(wide.as_ptr()), DESKTOP_CONTROL_FLAGS(0), false, access) {
                Ok(h) => h,
                Err(_) => CreateDesktopW(
                    PCWSTR(wide.as_ptr()),
                    PCWSTR::null(),
                    None,
                    DESKTOP_CONTROL_FLAGS(0),
                    access,
                    None,
                )
                .map_err(|e| {
                    UnyError::new(
                        ErrorCode::WsDesktopCreateFailed,
                        Severity::Error,
                        "Failed to create isolated AI Windows desktop",
                        e.to_string(),
                        "Windows rejected CreateDesktopW on current Window Station",
                        "Ensure UnyDesk runs in an interactive user session",
                        false,
                    )
                })?,
            };
            Ok(Self {
                name: name.to_string(),
                hdesk,
            })
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn launch_process(
        &self,
        command_line: &str,
        working_dir: Option<&str>,
        jobs: &Arc<JobGuard>,
    ) -> UnyResult<u32> {
        let mut cmd_wide = to_wide(command_line);
        let mut desktop_wide = to_wide(&format!("WinSta0\\{}", self.name));
        let dir_wide = working_dir.map(to_wide);

        unsafe {
            let mut si = STARTUPINFOW::default();
            si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            si.lpDesktop = PWSTR(desktop_wide.as_mut_ptr());
            si.dwFlags = STARTF_USESHOWWINDOW;
            si.wShowWindow = SW_SHOWNORMAL.0 as u16;

            let mut pi = PROCESS_INFORMATION::default();
            CreateProcessW(
                PCWSTR::null(),
                PWSTR(cmd_wide.as_mut_ptr()),
                None,
                None,
                false,
                CREATE_NEW_CONSOLE,
                None,
                dir_wide
                    .as_ref()
                    .map(|v| PCWSTR(v.as_ptr()))
                    .unwrap_or(PCWSTR::null()),
                &si,
                &mut pi,
            )
            .map_err(|e| {
                UnyError::new(
                    ErrorCode::WsProcessLaunchFailed,
                    Severity::Error,
                    "Failed to launch application in AI workspace",
                    format!("cmd={command_line}: {e}"),
                    "Executable not found or blocked by Windows",
                    "Verify the executable path and permissions",
                    false,
                )
            })?;

            let pid = pi.dwProcessId;
            let _ = jobs.assign_pid(pid);
            let _ = CloseHandle(pi.hThread);
            let _ = CloseHandle(pi.hProcess);
            Ok(pid)
        }
    }

    pub fn list_windows(&self) -> Vec<WindowInfo> {
        let mut results: Vec<WindowInfo> = Vec::new();
        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let list = &mut *(lparam.0 as *mut Vec<WindowInfo>);
            let visible = IsWindowVisible(hwnd).as_bool();
            let len = GetWindowTextLengthW(hwnd);
            if len > 0 {
                let mut buf = vec![0u16; (len + 1) as usize];
                let copied = GetWindowTextW(hwnd, &mut buf);
                let title = String::from_utf16_lossy(&buf[..copied as usize]);
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                let mut rect = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rect);
                list.push(WindowInfo {
                    hwnd: hwnd.0 as isize,
                    pid,
                    title,
                    visible,
                    x: rect.left,
                    y: rect.top,
                    width: rect.right - rect.left,
                    height: rect.bottom - rect.top,
                });
            }
            BOOL(1)
        }

        unsafe {
            let _ = EnumDesktopWindows(
                self.hdesk,
                Some(enum_cb),
                LPARAM(&mut results as *mut _ as isize),
            );
        }
        results
    }
}

impl Drop for IsolatedDesktop {
    fn drop(&mut self) {
        unsafe {
            if !self.hdesk.is_invalid() {
                let _ = CloseDesktop(self.hdesk);
            }
        }
    }
}

/// Captures a specific HWND without activating or focusing it, using PrintWindow.
pub fn capture_window_png(hwnd_val: isize) -> UnyResult<(Vec<u8>, u32, u32)> {
    unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).map_err(|e| {
            UnyError::new(
                ErrorCode::WsWindowNotFound,
                Severity::Warning,
                "Target window not found",
                e.to_string(),
                "Window was closed or invalid HWND",
                "Refresh window list",
                false,
            )
        })?;
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);

        let hdc_screen = GetDC(None);
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let hbm = CreateCompatibleBitmap(hdc_screen, width, height);
        let old = SelectObject(hdc_mem, hbm);

        let ok = PrintWindow(
            hwnd,
            hdc_mem,
            windows::Win32::Storage::Xps::PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT),
        )
        .as_bool();
        if !ok {
            let hdc_win = GetDC(hwnd);
            let _ = BitBlt(hdc_mem, 0, 0, width, height, hdc_win, 0, 0, SRCCOPY);
            ReleaseDC(hwnd, hdc_win);
        }

        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        let mut bgra = vec![0u8; (width * height * 4) as usize];
        GetDIBits(
            hdc_mem,
            hbm,
            0,
            height as u32,
            Some(bgra.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbm);
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(None, hdc_screen);

        // Convert BGRA -> RGBA
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }

        let img = image::RgbaImage::from_raw(width as u32, height as u32, bgra).ok_or_else(|| {
            UnyError::new(
                ErrorCode::VisCaptureFailed,
                Severity::Error,
                "Failed to build image buffer",
                "RgbaImage::from_raw returned None",
                "Invalid window dimensions",
                "Retry capture",
                true,
            )
        })?;

        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .map_err(|e| {
                UnyError::new(
                    ErrorCode::VisCaptureFailed,
                    Severity::Error,
                    "Failed to encode window PNG",
                    e.to_string(),
                    "PNG encoder error",
                    "Retry capture",
                    true,
                )
            })?;

        Ok((out.into_inner(), width as u32, height as u32))
    }
}

/// Sends a targeted background mouse click to a specific window client coordinate
/// via PostMessageW WITHOUT moving the physical cursor or stealing focus.
pub fn post_targeted_click(hwnd_val: isize, client_x: i32, client_y: i32) -> UnyResult<()> {
    unsafe {
        let mut hwnd = HWND(hwnd_val as *mut _);
        let mut point = POINT { x: client_x, y: client_y };
        let mut bounds = RECT::default();
        GetClientRect(hwnd, &mut bounds).map_err(|e| UnyError::new(ErrorCode::WsWindowNotFound, Severity::Warning, "Invalid target window", e.to_string(), "Window is unavailable", "Refresh window list", false))?;
        if point.x < 0 || point.y < 0 || point.x >= bounds.right || point.y >= bounds.bottom {
            return Err(UnyError::new(ErrorCode::WsWindowNotFound, Severity::Warning, "Click outside target client area", "Coordinates out of bounds", "Invalid click point", "Use client-relative coordinates", false));
        }
        for _ in 0..32 {
            let child = ChildWindowFromPointEx(hwnd, point, CWP_SKIPDISABLED | CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT);
            if child.0.is_null() || child == hwnd { break; }
            let _ = MapWindowPoints(hwnd, child, std::slice::from_mut(&mut point));
            hwnd = child;
        }
        let lparam = LPARAM(((point.y & 0xFFFF) << 16 | (point.x & 0xFFFF)) as isize);
        let _ = PostMessageW(hwnd, WM_MOUSEMOVE, WPARAM(0), lparam);
        PostMessageW(hwnd, WM_LBUTTONDOWN, WPARAM(1), lparam).map_err(|e| {
            UnyError::new(
                ErrorCode::WsWindowNotFound,
                Severity::Warning,
                "Failed to post click to window",
                e.to_string(),
                "Window handle invalid or elevated (UIPI)",
                "Ensure target window is not elevated above UnyDesk",
                false,
            )
        })?;
        PostMessageW(hwnd, WM_LBUTTONUP, WPARAM(0), lparam).map_err(|e| UnyError::new(ErrorCode::WsWindowNotFound, Severity::Warning, "Failed to post mouse release", e.to_string(), "Invalid or inaccessible window", "Verify target window", false))?;
        Ok(())
    }
}

/// Sends targeted Unicode text input to a window via WM_CHAR without touching physical keyboard.
pub fn post_targeted_text(hwnd_val: isize, text: &str) -> UnyResult<()> {
    unsafe {
        let mut hwnd = HWND(hwnd_val as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return Err(UnyError::new(ErrorCode::WsWindowNotFound, Severity::Warning, "Invalid text target", "Window no longer exists", "Invalid window handle", "Refresh window list", false));
        }
        if GetAncestor(hwnd, GA_ROOT) == hwnd {
            let tid = GetWindowThreadProcessId(hwnd, None);
            let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            if GetGUIThreadInfo(tid, &mut info).is_ok() && !info.hwndFocus.0.is_null() && IsChild(hwnd, info.hwndFocus).as_bool() {
                hwnd = info.hwndFocus;
            } else {
                return Err(UnyError::new(ErrorCode::WsWindowNotFound, Severity::Warning, "No focused child control", "Top-level window is not an explicit text control", "No confirmed input target", "Use the child HWND or UI Automation set value", false));
            }
        }
        for ch in text.encode_utf16() {
            PostMessageW(hwnd, WM_CHAR, WPARAM(ch as usize), LPARAM(1)).map_err(|e| UnyError::new(ErrorCode::WsWindowNotFound, Severity::Warning, "Failed to post Unicode input", e.to_string(), "Invalid or inaccessible window", "Verify target window", false))?;
        }
        let _ = LRESULT(0);
        let _ = (WM_KEYDOWN, WM_KEYUP);
        Ok(())
    }
}


pub fn root_window(hwnd: isize) -> isize {
    unsafe { GetAncestor(HWND(hwnd as *mut _), GA_ROOT).0 as isize }
}

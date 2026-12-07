use serde::{Deserialize, Serialize};
use unydesk_core::{ErrorCode, Severity, UnyError, UnyResult};
use windows::core::{BSTR, Interface};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
    IUIAutomationValuePattern, TreeScope_Descendants, UIA_InvokePatternId,
    UIA_NamePropertyId, UIA_ValuePatternId,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiElementInfo {
    pub name: String,
    pub automation_id: String,
    pub control_type: i32,
    pub class_name: String,
    pub bounding_rect: [f64; 4],
}

fn with_uia<F, R>(f: F) -> UnyResult<R>
where
    F: FnOnce(&IUIAutomation) -> UnyResult<R>,
{
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| {
                UnyError::new(
                    ErrorCode::UiaInitFailed,
                    Severity::Error,
                    "Failed to initialize Windows UI Automation",
                    e.to_string(),
                    "COM / CUIAutomation initialization failed",
                    "Ensure UnyDesk runs in a standard desktop session",
                    false,
                )
            })?;
        f(&uia)
    }
}

pub fn inspect_window_elements(hwnd_val: isize, max_elements: usize) -> UnyResult<Vec<UiElementInfo>> {
    with_uia(|uia| unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        let root = uia.ElementFromHandle(hwnd).map_err(|e| {
            UnyError::new(
                ErrorCode::WsWindowNotFound,
                Severity::Warning,
                "Failed to attach UI Automation to window",
                e.to_string(),
                "Window closed or inaccessible",
                "Refresh window list",
                false,
            )
        })?;

        let true_cond = uia.CreateTrueCondition().map_err(|e| {
            UnyError::new(
                ErrorCode::UiaInitFailed,
                Severity::Error,
                "Failed to create UIA condition",
                e.to_string(),
                "UIA internal error",
                "Retry",
                true,
            )
        })?;

        let found = root
            .FindAll(TreeScope_Descendants, &true_cond)
            .map_err(|e| {
                UnyError::new(
                    ErrorCode::UiaElementNotFound,
                    Severity::Warning,
                    "Failed to enumerate UIA descendants",
                    e.to_string(),
                    "Window UI tree unavailable",
                    "Retry or use screenshot vision",
                    true,
                )
            })?;

        let count = found.Length().unwrap_or(0).min(max_elements as i32);
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            if let Ok(el) = found.GetElement(i) {
                let name = el.CurrentName().map(|s| s.to_string()).unwrap_or_default();
                let automation_id = el
                    .CurrentAutomationId()
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                let control_type = el.CurrentControlType().map(|c| c.0).unwrap_or(0);
                let class_name = el
                    .CurrentClassName()
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                let rect = el.CurrentBoundingRectangle().unwrap_or_default();
                out.push(UiElementInfo {
                    name,
                    automation_id,
                    control_type,
                    class_name,
                    bounding_rect: [
                        rect.left as f64,
                        rect.top as f64,
                        (rect.right - rect.left) as f64,
                        (rect.bottom - rect.top) as f64,
                    ],
                });
            }
        }
        Ok(out)
    })
}

fn find_by_name(uia: &IUIAutomation, hwnd_val: isize, name: &str) -> UnyResult<IUIAutomationElement> {
    unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        let root = uia.ElementFromHandle(hwnd).map_err(|e| {
            UnyError::new(
                ErrorCode::WsWindowNotFound,
                Severity::Warning,
                "Target window not found",
                e.to_string(),
                "Invalid HWND",
                "Refresh windows",
                false,
            )
        })?;

        let var = windows::core::VARIANT::from(BSTR::from(name));
        let cond = uia.CreatePropertyCondition(UIA_NamePropertyId, &var).map_err(|e| {
            UnyError::new(
                ErrorCode::UiaInitFailed,
                Severity::Error,
                "Failed to build UIA property condition",
                e.to_string(),
                "UIA error",
                "Retry",
                true,
            )
        })?;

        root.FindFirst(TreeScope_Descendants, &cond).map_err(|e| {
            UnyError::new(
                ErrorCode::UiaElementNotFound,
                Severity::Warning,
                "UI element not found",
                format!("name={name}: {e}"),
                "Element does not exist or has a different accessible name",
                "Inspect window elements first",
                false,
            )
        })
    }
}

pub fn invoke_element_by_name(hwnd_val: isize, name: &str) -> UnyResult<()> {
    with_uia(|uia| unsafe {
        let el = find_by_name(uia, hwnd_val, name)?;
        let pat_unk = el.GetCurrentPattern(UIA_InvokePatternId).map_err(|e| {
            UnyError::new(
                ErrorCode::UiaActionUnsupported,
                Severity::Warning,
                "Element does not support InvokePattern",
                e.to_string(),
                "Control is not invokable via UIA",
                "Use targeted post_click coordinates instead",
                false,
            )
        })?;
        let invoke: IUIAutomationInvokePattern = pat_unk.cast().map_err(|e| {
            UnyError::new(
                ErrorCode::UiaActionUnsupported,
                Severity::Warning,
                "Failed to cast InvokePattern",
                e.to_string(),
                "Control pattern mismatch",
                "Use targeted post_click",
                false,
            )
        })?;
        invoke.Invoke().map_err(|e| {
            UnyError::new(
                ErrorCode::UiaActionUnsupported,
                Severity::Warning,
                "Invoke failed",
                e.to_string(),
                "Control disabled or busy",
                "Check control state",
                true,
            )
        })
    })
}

pub fn set_element_value_by_name(hwnd_val: isize, name: &str, value: &str) -> UnyResult<()> {
    with_uia(|uia| unsafe {
        let el = find_by_name(uia, hwnd_val, name)?;
        let pat_unk = el.GetCurrentPattern(UIA_ValuePatternId).map_err(|e| {
            UnyError::new(
                ErrorCode::UiaActionUnsupported,
                Severity::Warning,
                "Element does not support ValuePattern",
                e.to_string(),
                "Control is not a text/value input",
                "Use targeted text input instead",
                false,
            )
        })?;
        let val_pat: IUIAutomationValuePattern = pat_unk.cast().map_err(|e| {
            UnyError::new(
                ErrorCode::UiaActionUnsupported,
                Severity::Warning,
                "Failed to cast ValuePattern",
                e.to_string(),
                "Pattern mismatch",
                "Use targeted text input",
                false,
            )
        })?;
        let bstr = BSTR::from(value);
        val_pat.SetValue(&bstr).map_err(|e| {
            UnyError::new(
                ErrorCode::UiaActionUnsupported,
                Severity::Warning,
                "SetValue failed",
                e.to_string(),
                "Control read-only or disabled",
                "Check control state",
                false,
            )
        })
    })
}

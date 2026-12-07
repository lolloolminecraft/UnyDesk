use crate::error::{ErrorCode, Severity, UnyError, UnyResult};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};

/// Holds a Windows Job Object configured with KILL_ON_JOB_CLOSE so all owned child
/// processes terminate automatically even if UnyDesk is killed via Task Manager.
pub struct JobGuard {
    handle: HANDLE,
}

unsafe impl Send for JobGuard {}
unsafe impl Sync for JobGuard {}

impl JobGuard {
    pub fn new() -> UnyResult<Self> {
        unsafe {
            let handle = CreateJobObjectW(None, None).map_err(|e| {
                UnyError::new(
                    ErrorCode::CoreJobObjectFailed,
                    Severity::Critical,
                    "Failed to create Windows Job Object",
                    e.to_string(),
                    "Insufficient privileges or Windows subsystem error",
                    "Restart UnyDesk and check Windows event logs",
                    false,
                )
            })?;

            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .map_err(|e| {
                let _ = CloseHandle(handle);
                UnyError::new(
                    ErrorCode::CoreJobObjectFailed,
                    Severity::Critical,
                    "Failed to configure Job Object limits",
                    e.to_string(),
                    "Windows rejected KILL_ON_JOB_CLOSE limit",
                    "Check if UnyDesk is already inside a restricted nested job",
                    false,
                )
            })?;

            Ok(Self { handle })
        }
    }

    pub fn assign_pid(&self, pid: u32) -> UnyResult<()> {
        unsafe {
            let proc_handle =
                OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, false, pid).map_err(|e| {
                    UnyError::new(
                        ErrorCode::CoreJobObjectFailed,
                        Severity::Warning,
                        "Failed to open child process for Job assignment",
                        format!("pid={pid}: {e}"),
                        "Process exited before assignment or access denied",
                        "No action needed if child already exited",
                        false,
                    )
                })?;

            let res = AssignProcessToJobObject(self.handle, proc_handle);
            let _ = CloseHandle(proc_handle);
            res.map_err(|e| {
                UnyError::new(
                    ErrorCode::CoreJobObjectFailed,
                    Severity::Warning,
                    "Failed to assign child process to Job Object",
                    format!("pid={pid}: {e}"),
                    "Child process may be in an incompatible job or already exited",
                    "Ensure child process is tracked manually",
                    false,
                )
            })
        }
    }
}

impl Drop for JobGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.handle.is_invalid() {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

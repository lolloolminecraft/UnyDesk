use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
    Error,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ErrorCode {
    // Core (UNY-CORE)
    #[serde(rename = "UNY-CORE-0001")]
    CoreInitFailed,
    #[serde(rename = "UNY-CORE-0002")]
    CoreConfigLoadFailed,
    #[serde(rename = "UNY-CORE-0003")]
    CoreConfigSaveFailed,
    #[serde(rename = "UNY-CORE-0004")]
    CoreSecretStoreFailed,
    #[serde(rename = "UNY-CORE-0005")]
    CoreJobObjectFailed,
    #[serde(rename = "UNY-CORE-0006")]
    CoreUnsupportedOs,

    // MCP (UNY-MCP)
    #[serde(rename = "UNY-MCP-0001")]
    McpBindFailed,
    #[serde(rename = "UNY-MCP-0002")]
    McpInvalidRequest,
    #[serde(rename = "UNY-MCP-0003")]
    McpToolNotFound,
    #[serde(rename = "UNY-MCP-0004")]
    McpInvalidParams,
    #[serde(rename = "UNY-MCP-0005")]
    McpOperationCancelled,
    #[serde(rename = "UNY-MCP-0006")]
    McpPaused,

    // Auth (UNY-AUTH)
    #[serde(rename = "UNY-AUTH-0001")]
    AuthUnauthorized,
    #[serde(rename = "UNY-AUTH-0002")]
    AuthTokenExpired,
    #[serde(rename = "UNY-AUTH-0003")]
    AuthClientAlreadyPaired,
    #[serde(rename = "UNY-AUTH-0004")]
    AuthPairingPending,
    #[serde(rename = "UNY-AUTH-0005")]
    AuthReplayDetected,
    #[serde(rename = "UNY-AUTH-0006")]
    AuthForbiddenFromMcp,

    // Cloudflare Tunnel (UNY-CF)
    #[serde(rename = "UNY-CF-0001")]
    CfBinaryMissing,
    #[serde(rename = "UNY-CF-0002")]
    CfDownloadFailed,
    #[serde(rename = "UNY-CF-0003")]
    CfChecksumMismatch,
    #[serde(rename = "UNY-CF-0004")]
    CfTokenMissing,
    #[serde(rename = "UNY-CF-0005")]
    CfStartFailed,
    #[serde(rename = "UNY-CF-0006")]
    CfEndpointUnreachable,

    // Workspace (UNY-WS)
    #[serde(rename = "UNY-WS-0001")]
    WsDesktopCreateFailed,
    #[serde(rename = "UNY-WS-0002")]
    WsProcessLaunchFailed,
    #[serde(rename = "UNY-WS-0003")]
    WsMainSpaceDenied,
    #[serde(rename = "UNY-WS-0004")]
    WsWindowNotFound,

    // UI Automation (UNY-UIA)
    #[serde(rename = "UNY-UIA-0001")]
    UiaInitFailed,
    #[serde(rename = "UNY-UIA-0002")]
    UiaElementNotFound,
    #[serde(rename = "UNY-UIA-0003")]
    UiaActionUnsupported,

    // Browser (UNY-BRW)
    #[serde(rename = "UNY-BRW-0001")]
    BrwNotFound,
    #[serde(rename = "UNY-BRW-0002")]
    BrwCdpConnectFailed,
    #[serde(rename = "UNY-BRW-0003")]
    BrwTabNotFound,
    #[serde(rename = "UNY-BRW-0004")]
    BrwActionFailed,

    // CLI (UNY-CLI)
    #[serde(rename = "UNY-CLI-0001")]
    CliSpawnFailed,
    #[serde(rename = "UNY-CLI-0002")]
    CliTimeout,
    #[serde(rename = "UNY-CLI-0003")]
    CliSessionNotFound,
    #[serde(rename = "UNY-CLI-0004")]
    CliCancelled,

    // Filesystem (UNY-FS)
    #[serde(rename = "UNY-FS-0001")]
    FsNotFound,
    #[serde(rename = "UNY-FS-0002")]
    FsAccessDenied,
    #[serde(rename = "UNY-FS-0003")]
    FsIoError,
    #[serde(rename = "UNY-FS-0004")]
    FsArchiveFailed,

    // Vision (UNY-VIS)
    #[serde(rename = "UNY-VIS-0001")]
    VisCaptureFailed,
    #[serde(rename = "UNY-VIS-0002")]
    VisOcrFailed,
    #[serde(rename = "UNY-VIS-0003")]
    VisMediaProcessFailed,

    // Audio (UNY-AUD)
    #[serde(rename = "UNY-AUD-0001")]
    AudCaptureDisabled,
    #[serde(rename = "UNY-AUD-0002")]
    AudLoopbackFailed,
    #[serde(rename = "UNY-AUD-0003")]
    AudTranscribeFailed,
    #[serde(rename = "UNY-AUD-0004")]
    AudHardwareForbidden,

    // Updater (UNY-UPD)
    #[serde(rename = "UNY-UPD-0001")]
    UpdCheckFailed,
    #[serde(rename = "UNY-UPD-0002")]
    UpdDownloadFailed,
    #[serde(rename = "UNY-UPD-0003")]
    UpdChecksumMismatch,
    #[serde(rename = "UNY-UPD-0004")]
    UpdSignatureInvalid,
    #[serde(rename = "UNY-UPD-0005")]
    UpdApplyFailed,

    // Installer (UNY-INST)
    #[serde(rename = "UNY-INST-0001")]
    InstWebView2Missing,
}

impl ErrorCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::CoreInitFailed => "UNY-CORE-0001",
            Self::CoreConfigLoadFailed => "UNY-CORE-0002",
            Self::CoreConfigSaveFailed => "UNY-CORE-0003",
            Self::CoreSecretStoreFailed => "UNY-CORE-0004",
            Self::CoreJobObjectFailed => "UNY-CORE-0005",
            Self::CoreUnsupportedOs => "UNY-CORE-0006",
            Self::McpBindFailed => "UNY-MCP-0001",
            Self::McpInvalidRequest => "UNY-MCP-0002",
            Self::McpToolNotFound => "UNY-MCP-0003",
            Self::McpInvalidParams => "UNY-MCP-0004",
            Self::McpOperationCancelled => "UNY-MCP-0005",
            Self::McpPaused => "UNY-MCP-0006",
            Self::AuthUnauthorized => "UNY-AUTH-0001",
            Self::AuthTokenExpired => "UNY-AUTH-0002",
            Self::AuthClientAlreadyPaired => "UNY-AUTH-0003",
            Self::AuthPairingPending => "UNY-AUTH-0004",
            Self::AuthReplayDetected => "UNY-AUTH-0005",
            Self::AuthForbiddenFromMcp => "UNY-AUTH-0006",
            Self::CfBinaryMissing => "UNY-CF-0001",
            Self::CfDownloadFailed => "UNY-CF-0002",
            Self::CfChecksumMismatch => "UNY-CF-0003",
            Self::CfTokenMissing => "UNY-CF-0004",
            Self::CfStartFailed => "UNY-CF-0005",
            Self::CfEndpointUnreachable => "UNY-CF-0006",
            Self::WsDesktopCreateFailed => "UNY-WS-0001",
            Self::WsProcessLaunchFailed => "UNY-WS-0002",
            Self::WsMainSpaceDenied => "UNY-WS-0003",
            Self::WsWindowNotFound => "UNY-WS-0004",
            Self::UiaInitFailed => "UNY-UIA-0001",
            Self::UiaElementNotFound => "UNY-UIA-0002",
            Self::UiaActionUnsupported => "UNY-UIA-0003",
            Self::BrwNotFound => "UNY-BRW-0001",
            Self::BrwCdpConnectFailed => "UNY-BRW-0002",
            Self::BrwTabNotFound => "UNY-BRW-0003",
            Self::BrwActionFailed => "UNY-BRW-0004",
            Self::CliSpawnFailed => "UNY-CLI-0001",
            Self::CliTimeout => "UNY-CLI-0002",
            Self::CliSessionNotFound => "UNY-CLI-0003",
            Self::CliCancelled => "UNY-CLI-0004",
            Self::FsNotFound => "UNY-FS-0001",
            Self::FsAccessDenied => "UNY-FS-0002",
            Self::FsIoError => "UNY-FS-0003",
            Self::FsArchiveFailed => "UNY-FS-0004",
            Self::VisCaptureFailed => "UNY-VIS-0001",
            Self::VisOcrFailed => "UNY-VIS-0002",
            Self::VisMediaProcessFailed => "UNY-VIS-0003",
            Self::AudCaptureDisabled => "UNY-AUD-0001",
            Self::AudLoopbackFailed => "UNY-AUD-0002",
            Self::AudTranscribeFailed => "UNY-AUD-0003",
            Self::AudHardwareForbidden => "UNY-AUD-0004",
            Self::UpdCheckFailed => "UNY-UPD-0001",
            Self::UpdDownloadFailed => "UNY-UPD-0002",
            Self::UpdChecksumMismatch => "UNY-UPD-0003",
            Self::UpdSignatureInvalid => "UNY-UPD-0004",
            Self::UpdApplyFailed => "UNY-UPD-0005",
            Self::InstWebView2Missing => "UNY-INST-0001",
        }
    }

    pub fn category(&self) -> &'static str {
        let s = self.as_str();
        s.split('-').nth(1).unwrap_or("CORE")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnyError {
    pub code: ErrorCode,
    pub category: String,
    pub severity: Severity,
    pub message: String,
    pub technical_details: String,
    pub probable_cause: String,
    pub remediation: String,
    pub retryable: bool,
}

impl UnyError {
    pub fn new(
        code: ErrorCode,
        severity: Severity,
        message: impl Into<String>,
        technical_details: impl Into<String>,
        probable_cause: impl Into<String>,
        remediation: impl Into<String>,
        retryable: bool,
    ) -> Self {
        Self {
            code,
            category: code.category().to_string(),
            severity,
            message: message.into(),
            technical_details: technical_details.into(),
            probable_cause: probable_cause.into(),
            remediation: remediation.into(),
            retryable,
        }
    }
}

impl fmt::Display for UnyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}: {}", self.code.as_str(), self.message, self.technical_details)
    }
}

impl std::error::Error for UnyError {}

pub type UnyResult<T> = Result<T, UnyError>;

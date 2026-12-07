use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use futures_util::StreamExt;
use parking_lot::Mutex;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use unydesk_core::{AppContext, ErrorCode, Severity, UnyError, UnyResult};

/// Embedded Ed25519 public verifying key (base64) for release signature verification.
/// Private keys are NEVER embedded in source code; see docs/UPDATES_SIGNING.md.
const EMBEDDED_PUBLIC_KEY_B64: &str = match option_env!("UNYDESK_UPDATE_PUBLIC_KEY_B64") {
    Some(key) => key,
    None => "",
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub version: String,
    pub notes: String,
    pub download_url: String,
    pub sha256: String,
    pub signature_b64: Option<String>,
    pub published_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateStatus {
    pub current_version: String,
    pub available_version: Option<ReleaseInfo>,
    pub has_backup: bool,
    pub download_progress_percent: u8,
    pub last_checked: Option<String>,
}

pub struct UpdateManager {
    ctx: Arc<AppContext>,
    current_version: String,
    available: Mutex<Option<ReleaseInfo>>,
    progress: Mutex<u8>,
    http: reqwest::Client,
}

impl UpdateManager {
    pub fn new(ctx: Arc<AppContext>, current_version: &str) -> Self {
        Self {
            ctx,
            current_version: current_version.to_string(),
            available: Mutex::new(None),
            progress: Mutex::new(0),
            http: reqwest::Client::builder()
                .user_agent("UnyDesk-Updater/1.0")
                .timeout(std::time::Duration::from_secs(60))
                .build()
                .unwrap(),
        }
    }

    pub async fn check_for_updates(&self) -> UnyResult<Option<ReleaseInfo>> {
        let channel = self.ctx.config.lock().update_channel.clone();
        let url = format!("{}/latest", channel.trim_end_matches('/'));

        let resp = self.http.get(&url).send().await.map_err(|e| {
            UnyError::new(
                ErrorCode::UpdCheckFailed,
                Severity::Warning,
                "Failed to check for UnyDesk updates",
                e.to_string(),
                "Network unreachable or GitHub Releases unavailable",
                "Check internet connection and retry",
                true,
            )
        })?;

        if !resp.status().is_success() {
            return Err(UnyError::new(
                ErrorCode::UpdCheckFailed,
                Severity::Warning,
                "Update server returned non-success status",
                format!("HTTP {}", resp.status()),
                "No published releases yet or rate limited",
                "Try again later",
                true,
            ));
        }

        let rel: serde_json::Value = resp.json().await.map_err(|e| {
            UnyError::new(
                ErrorCode::UpdCheckFailed,
                Severity::Warning,
                "Invalid release metadata",
                e.to_string(),
                "Unexpected JSON from update channel",
                "Retry",
                true,
            )
        })?;

        let tag = rel["tag_name"].as_str().unwrap_or("0.0.0").trim_start_matches('v');
        let cur = Version::parse(&self.current_version).unwrap_or_else(|_| Version::new(1, 0, 0));
        let remote = Version::parse(tag).unwrap_or_else(|_| Version::new(0, 0, 0));

        if remote <= cur {
            *self.available.lock() = None;
            return Ok(None);
        }

        let target_asset_name = if self.ctx.paths.is_portable {
            "UnyDesk-Portable-x64.zip"
        } else {
            "UnyDesk-Setup-x64.exe"
        };

        let asset_url = rel["assets"]
            .as_array()
            .and_then(|arr| arr.iter().find(|a| a["name"].as_str() == Some(target_asset_name)))
            .and_then(|a| a["browser_download_url"].as_str())
            .unwrap_or("")
            .to_string();

        if asset_url.is_empty() {
            return Ok(None);
        }

        let body = rel["body"].as_str().unwrap_or("");
        let sha256 = extract_field(body, &format!("SHA256-{target_asset_name}:")).unwrap_or_default();
        let sig = extract_field(body, &format!("SIG-{target_asset_name}:"));

        let info = ReleaseInfo {
            version: remote.to_string(),
            notes: body.to_string(),
            download_url: asset_url,
            sha256,
            signature_b64: sig,
            published_at: rel["published_at"].as_str().unwrap_or("").to_string(),
        };
        *self.available.lock() = Some(info.clone());
        Ok(Some(info))
    }

    /// Resumable download to temp directory, then verifies SHA-256 and Ed25519 signature.
    pub async fn download_and_verify(&self, info: &ReleaseInfo) -> UnyResult<PathBuf> {
        if info.sha256.len() != 64 || !info.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(UnyError::new(
                ErrorCode::UpdChecksumMismatch, Severity::Critical,
                "Missing or invalid update checksum", "Expected 64 hexadecimal characters",
                "Release is missing valid artifact metadata", "Use a verified manual release", false,
            ));
        }
        let signature = info.signature_b64.as_deref().filter(|s| !s.trim().is_empty()).ok_or_else(|| {
            UnyError::new(ErrorCode::UpdSignatureInvalid, Severity::Critical,
                "Update signature missing", "No signature for this artifact",
                "Release is unsigned", "Use a verified manual release", false)
        })?;
        verify_ed25519_hex(&info.sha256.to_ascii_lowercase(), signature, EMBEDDED_PUBLIC_KEY_B64)?;
        let dest = self
            .ctx
            .paths
            .temp_dir
            .join(format!("unydesk-update-{}.pkg", info.version));
        let existing_len = tokio::fs::metadata(&dest).await.map(|m| m.len()).unwrap_or(0);

        let mut req = self.http.get(&info.download_url);
        if existing_len > 0 {
            req = req.header("Range", format!("bytes={existing_len}-"));
        }

        let resp = req.send().await.map_err(|e| {
            UnyError::new(
                ErrorCode::UpdDownloadFailed,
                Severity::Error,
                "Update download failed",
                e.to_string(),
                "Connection error",
                "Retry update download (supports resume)",
                true,
            )
        })?;

        let append = resp.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        let total_len = resp.content_length().map(|l| l + if append { existing_len } else { 0 });

        let mut file = if append {
            tokio::fs::OpenOptions::new().append(true).open(&dest).await
        } else {
            tokio::fs::File::create(&dest).await
        }
        .map_err(|e| {
            UnyError::new(
                ErrorCode::FsIoError,
                Severity::Error,
                "Failed to open temp update file",
                e.to_string(),
                "Disk error",
                "Check temp dir permissions",
                true,
            )
        })?;

        let mut downloaded = if append { existing_len } else { 0 };
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let data = chunk.map_err(|e| {
                UnyError::new(
                    ErrorCode::UpdDownloadFailed,
                    Severity::Error,
                    "Update download interrupted",
                    e.to_string(),
                    "Network drop",
                    "Retry to resume download",
                    true,
                )
            })?;
            tokio::io::AsyncWriteExt::write_all(&mut file, &data)
                .await
                .map_err(|e| {
                    UnyError::new(
                        ErrorCode::FsIoError,
                        Severity::Error,
                        "Failed writing update chunk",
                        e.to_string(),
                        "Disk full",
                        "Free disk space",
                        true,
                    )
                })?;
            downloaded += data.len() as u64;
            if let Some(tot) = total_len {
                if tot > 0 {
                    *self.progress.lock() = ((downloaded * 100) / tot).min(100) as u8;
                }
            }
        }

        // Verify SHA-256 checksum
        let bytes = tokio::fs::read(&dest).await.map_err(|e| {
            UnyError::new(
                ErrorCode::FsIoError,
                Severity::Error,
                "Failed to read downloaded update",
                e.to_string(),
                "File missing",
                "Retry download",
                true,
            )
        })?;
        let actual_sha = hex::encode(Sha256::digest(&bytes));
        if !actual_sha.eq_ignore_ascii_case(&info.sha256) {
            let _ = tokio::fs::remove_file(&dest).await;
            return Err(UnyError::new(
                ErrorCode::UpdChecksumMismatch,
                Severity::Critical,
                "Update SHA-256 checksum mismatch",
                format!("expected={}, actual={actual_sha}", info.sha256),
                "File corrupted or tampered",
                "Delete temp update and retry",
                false,
            ));
        }

        verify_ed25519_hex(&actual_sha, signature, EMBEDDED_PUBLIC_KEY_B64)?;

        Ok(dest)
    }

    pub fn backup_current_binary(&self) -> UnyResult<PathBuf> {
        let cur_exe = std::env::current_exe().map_err(|e| {
            UnyError::new(
                ErrorCode::UpdApplyFailed,
                Severity::Error,
                "Cannot locate current executable for backup",
                e.to_string(),
                "OS path error",
                "Retry",
                false,
            )
        })?;
        let backup_path = self.ctx.paths.backups_dir.join("unydesk-prev.exe");
        std::fs::copy(&cur_exe, &backup_path).map_err(|e| {
            UnyError::new(
                ErrorCode::UpdApplyFailed,
                Severity::Error,
                "Failed to create backup before update",
                e.to_string(),
                "Permission denied or disk full",
                "Check backups directory",
                true,
            )
        })?;
        Ok(backup_path)
    }

    pub fn rollback_to_backup(&self) -> UnyResult<()> {
        let backup_path = self.ctx.paths.backups_dir.join("unydesk-prev.exe");
        if !backup_path.exists() {
            return Err(UnyError::new(
                ErrorCode::UpdApplyFailed,
                Severity::Warning,
                "No backup available for rollback",
                "backups/unydesk-prev.exe not found",
                "No previous update backup exists",
                "Reinstall desired version manually",
                false,
            ));
        }
        let cur_exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("UnyDesk.exe"));
        let staged = cur_exe.with_extension("exe.rollback");
        std::fs::copy(&backup_path, &staged).map_err(|e| {
            UnyError::new(
                ErrorCode::UpdApplyFailed,
                Severity::Error,
                "Failed to stage rollback binary",
                e.to_string(),
                "Permission denied",
                "Run with appropriate permissions",
                false,
            )
        })?;
        self.ctx
            .log("info", "UPD", "Staged rollback binary; restart to complete", None);
        Ok(())
    }

    pub fn status(&self) -> UpdateStatus {
        let has_backup = self.ctx.paths.backups_dir.join("unydesk-prev.exe").exists();
        UpdateStatus {
            current_version: self.current_version.clone(),
            available_version: self.available.lock().clone(),
            has_backup,
            download_progress_percent: *self.progress.lock(),
            last_checked: None,
        }
    }
}

pub fn verify_ed25519_hex(message: &str, sig_b64: &str, pub_b64: &str) -> UnyResult<()> {
    let pub_bytes = B64.decode(pub_b64).map_err(|e| {
        UnyError::new(
            ErrorCode::UpdSignatureInvalid,
            Severity::Critical,
            "Invalid verifying key encoding",
            e.to_string(),
            "Malformed public key",
            "Reinstall UnyDesk",
            false,
        )
    })?;
    let raw_key: [u8; 32] = if pub_bytes.len() == 44 {
        pub_bytes[12..44].try_into().unwrap()
    } else if pub_bytes.len() == 32 {
        pub_bytes.try_into().unwrap()
    } else {
        return Err(UnyError::new(
            ErrorCode::UpdSignatureInvalid,
            Severity::Critical,
            "Invalid Ed25519 key length",
            format!("len={}", pub_bytes.len()),
            "Malformed key",
            "Reinstall UnyDesk",
            false,
        ));
    };

    let vk = VerifyingKey::from_bytes(&raw_key).map_err(|e| {
        UnyError::new(
            ErrorCode::UpdSignatureInvalid,
            Severity::Critical,
            "Invalid Ed25519 verifying key",
            e.to_string(),
            "Key parse error",
            "Reinstall UnyDesk",
            false,
        )
    })?;

    let sig_bytes = B64.decode(sig_b64).map_err(|e| {
        UnyError::new(
            ErrorCode::UpdSignatureInvalid,
            Severity::Critical,
            "Invalid update signature encoding",
            e.to_string(),
            "Malformed base64 signature",
            "Abort update",
            false,
        )
    })?;
    let sig = Signature::from_slice(&sig_bytes).map_err(|e| {
        UnyError::new(
            ErrorCode::UpdSignatureInvalid,
            Severity::Critical,
            "Invalid Ed25519 signature bytes",
            e.to_string(),
            "Malformed signature",
            "Abort update",
            false,
        )
    })?;

    vk.verify(message.as_bytes(), &sig).map_err(|e| {
        UnyError::new(
            ErrorCode::UpdSignatureInvalid,
            Severity::Critical,
            "Update digital signature verification failed",
            e.to_string(),
            "Package not signed by official UnyDesk release key",
            "Do not install unverified update",
            false,
        )
    })
}

fn extract_field(body: &str, prefix: &str) -> Option<String> {
    for line in body.lines() {
        if let Some(rest) = line.trim().strip_prefix(prefix) {
            return Some(rest.trim().to_string());
        }
    }
    None
}

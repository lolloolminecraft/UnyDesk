use crate::error::{ErrorCode, Severity, UnyError, UnyResult};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData,
};

fn dpapi_protect(plaintext: &[u8]) -> UnyResult<Vec<u8>> {
    unsafe {
        let mut in_blob = CRYPT_INTEGER_BLOB {
            cbData: plaintext.len() as u32,
            pbData: plaintext.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(
            &mut in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| {
            UnyError::new(
                ErrorCode::CoreSecretStoreFailed,
                Severity::Critical,
                "DPAPI encryption failed",
                e.to_string(),
                "Windows DPAPI failed to protect secret data for the current user",
                "Verify Windows user profile DPAPI keys are healthy",
                false,
            )
        })?;

        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let result = slice.to_vec();
        let _ = LocalFree(HLOCAL(out_blob.pbData as *mut _));
        Ok(result)
    }
}

fn dpapi_unprotect(ciphertext: &[u8]) -> UnyResult<Vec<u8>> {
    unsafe {
        let mut in_blob = CRYPT_INTEGER_BLOB {
            cbData: ciphertext.len() as u32,
            pbData: ciphertext.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(
            &mut in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| {
            UnyError::new(
                ErrorCode::CoreSecretStoreFailed,
                Severity::Critical,
                "DPAPI decryption failed",
                e.to_string(),
                "Secret store was created by another Windows user or corrupted",
                "Reset pairing and re-enter tunnel token if user account changed",
                false,
            )
        })?;

        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let result = slice.to_vec();
        let _ = LocalFree(HLOCAL(out_blob.pbData as *mut _));
        Ok(result)
    }
}

pub struct SecretStore {
    path: PathBuf,
    cache: Mutex<HashMap<String, String>>,
}

impl SecretStore {
    pub fn open(path: impl AsRef<Path>) -> UnyResult<Self> {
        let path = path.as_ref().to_path_buf();
        let map = if path.exists() {
            let encrypted = std::fs::read(&path).map_err(|e| {
                UnyError::new(
                    ErrorCode::CoreSecretStoreFailed,
                    Severity::Error,
                    "Failed to read secret store",
                    e.to_string(),
                    "File locked or unreadable",
                    "Check permissions on secrets.dpapi",
                    true,
                )
            })?;
            if encrypted.is_empty() {
                HashMap::new()
            } else {
                let decrypted = dpapi_unprotect(&encrypted)?;
                serde_json::from_slice(&decrypted).map_err(|e| {
                    UnyError::new(
                        ErrorCode::CoreSecretStoreFailed,
                        Severity::Error,
                        "Corrupted secret store payload",
                        e.to_string(),
                        "Decrypted payload is not valid JSON",
                        "Delete secrets.dpapi and re-pair",
                        false,
                    )
                })?
            }
        } else {
            HashMap::new()
        };

        Ok(Self {
            path,
            cache: Mutex::new(map),
        })
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.cache.lock().get(key).cloned()
    }

    pub fn set(&self, key: &str, value: &str) -> UnyResult<()> {
        let mut guard = self.cache.lock();
        guard.insert(key.to_string(), value.to_string());
        self.persist(&guard)
    }

    pub fn remove(&self, key: &str) -> UnyResult<()> {
        let mut guard = self.cache.lock();
        guard.remove(key);
        self.persist(&guard)
    }

    pub fn redact_text(&self, input: &str) -> String {
        let guard = self.cache.lock();
        let mut out = input.to_string();
        for val in guard.values() {
            if val.len() >= 8 {
                out = out.replace(val, "[REDACTED]");
            }
        }
        out
    }

    fn persist(&self, map: &HashMap<String, String>) -> UnyResult<()> {
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_vec(map).map_err(|e| {
            UnyError::new(
                ErrorCode::CoreSecretStoreFailed,
                Severity::Error,
                "Failed to serialize secrets",
                e.to_string(),
                "Internal error",
                "Report issue",
                false,
            )
        })?;
        let encrypted = dpapi_protect(&json)?;
        std::fs::write(&self.path, encrypted).map_err(|e| {
            UnyError::new(
                ErrorCode::CoreSecretStoreFailed,
                Severity::Error,
                "Failed to write secret store",
                e.to_string(),
                "Disk error or permission denied",
                "Verify write access to data directory",
                true,
            )
        })
    }
}

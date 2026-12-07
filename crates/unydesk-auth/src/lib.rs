use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Duration, Utc};
use hmac::{Hmac, Mac};
use parking_lot::Mutex;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use unydesk_core::{ErrorCode, SecretStore, Severity, UnyError, UnyResult};

type HmacSha256 = Hmac<Sha256>;

const KEY_PAIRING_RECORD: &str = "auth.pairing_record";
const KEY_SIGNING_SECRET: &str = "auth.signing_secret";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairingStatus {
    Unpaired,
    PendingApproval,
    Paired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedClient {
    pub binding_id: String,
    pub client_id: String,
    pub client_name: String,
    pub redirect_uris: Vec<String>,
    pub paired_at: DateTime<Utc>,
    pub last_seen_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPairingRequest {
    pub request_id: String,
    pub client_id: String,
    pub client_name: String,
    pub redirect_uri: String,
    pub state: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub requested_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedPairing {
    client: PairedClient,
    active_refresh_hash: Option<String>,
    token_generation: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IssuedAuthCode {
    code: String,
    client_id: String,
    redirect_uri: String,
    code_challenge: String,
    expires_at: DateTime<Utc>,
    used: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ActiveSession {
    token_hash: String,
    client_id: String,
    binding_id: String,
    expires_at: DateTime<Utc>,
    generation: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthPublicState {
    pub status: PairingStatus,
    pub paired_client: Option<PairedClient>,
    pub pending_request: Option<PendingPairingRequest>,
    pub active_sessions_count: usize,
}

pub struct AuthManager {
    secrets: Arc<SecretStore>,
    signing_key: Vec<u8>,
    persisted: Mutex<Option<PersistedPairing>>,
    pending_request: Mutex<Option<PendingPairingRequest>>,
    approved_codes: Mutex<HashMap<String, IssuedAuthCode>>,
    sessions: Mutex<HashMap<String, ActiveSession>>,
    seen_nonces: Mutex<HashSet<String>>,
}

impl AuthManager {
    pub fn new(secrets: Arc<SecretStore>) -> UnyResult<Self> {
        let signing_key = match secrets.get(KEY_SIGNING_SECRET) {
            Some(hex_key) => hex::decode(&hex_key).unwrap_or_else(|_| Self::gen_random_bytes(32)),
            None => {
                let k = Self::gen_random_bytes(32);
                secrets.set(KEY_SIGNING_SECRET, &hex::encode(&k))?;
                k
            }
        };

        let persisted = secrets
            .get(KEY_PAIRING_RECORD)
            .and_then(|raw| serde_json::from_str::<PersistedPairing>(&raw).ok());

        Ok(Self {
            secrets,
            signing_key,
            persisted: Mutex::new(persisted),
            pending_request: Mutex::new(None),
            approved_codes: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()),
            seen_nonces: Mutex::new(HashSet::new()),
        })
    }

    fn gen_random_bytes(len: usize) -> Vec<u8> {
        let mut buf = vec![0u8; len];
        rand::thread_rng().fill_bytes(&mut buf);
        buf
    }

    fn gen_token(prefix: &str) -> String {
        format!("{prefix}_{}", URL_SAFE_NO_PAD.encode(Self::gen_random_bytes(32)))
    }

    fn hash_token(&self, token: &str) -> String {
        let mut mac = HmacSha256::new_from_slice(&self.signing_key).expect("HMAC key");
        mac.update(token.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    pub fn public_state(&self) -> AuthPublicState {
        let p = self.persisted.lock();
        let pending = self.pending_request.lock().clone();
        let status = if p.is_some() {
            PairingStatus::Paired
        } else if pending.is_some() {
            PairingStatus::PendingApproval
        } else {
            PairingStatus::Unpaired
        };
        let now = Utc::now();
        let active_sessions_count = self
            .sessions
            .lock()
            .values()
            .filter(|s| s.expires_at > now)
            .count();

        AuthPublicState {
            status,
            paired_client: p.as_ref().map(|x| x.client.clone()),
            pending_request: pending,
            active_sessions_count,
        }
    }

    /// OAuth 2.0 Dynamic Client Registration (RFC 7591).
    /// Enforces single trusted client: rejects new registration if already paired.
    pub fn register_client(&self, client_name: String, redirect_uris: Vec<String>) -> UnyResult<PairedClient> {
        let guard = self.persisted.lock();
        if guard.is_some() {
            return Err(UnyError::new(
                ErrorCode::AuthClientAlreadyPaired,
                Severity::Warning,
                "A trusted client is already paired with this UnyDesk instance",
                "Dynamic client registration rejected because single-client pairing is active",
                "Another client attempted to register while a trusted binding exists",
                "Use 'Delete binding and create new' in UnyDesk Security settings if you want to pair a new client",
                false,
            ));
        }
        drop(guard);

        let client = PairedClient {
            binding_id: format!("uny_bind_{}", uuid::Uuid::new_v4().simple()),
            client_id: format!("uny_cli_{}", URL_SAFE_NO_PAD.encode(Self::gen_random_bytes(16))),
            client_name: if client_name.is_empty() {
                "ChatGPT MCP Client".to_string()
            } else {
                client_name
            },
            redirect_uris,
            paired_at: Utc::now(),
            last_seen_at: None,
        };
        Ok(client)
    }

    /// Initiates OAuth authorization request; requires local user confirmation in UI.
    pub fn start_authorization(
        &self,
        client_id: String,
        client_name: String,
        redirect_uri: String,
        state: String,
        code_challenge: String,
        code_challenge_method: String,
    ) -> UnyResult<PendingPairingRequest> {
        if let Some(existing) = self.persisted.lock().as_ref() {
            if existing.client.client_id != client_id {
                return Err(UnyError::new(
                    ErrorCode::AuthClientAlreadyPaired,
                    Severity::Warning,
                    "Another client is already paired",
                    format!("Rejected client_id={client_id}"),
                    "Single trusted client policy prevents automatic replacement",
                    "Reset binding in UnyDesk UI before pairing a new client",
                    false,
                ));
            }
        }

        if code_challenge_method != "S256" && !code_challenge_method.is_empty() {
            return Err(UnyError::new(
                ErrorCode::AuthUnauthorized,
                Severity::Warning,
                "Unsupported PKCE method",
                format!("code_challenge_method={code_challenge_method}"),
                "Only S256 PKCE is supported",
                "Ensure OAuth client uses S256",
                false,
            ));
        }

        let req = PendingPairingRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            client_id,
            client_name,
            redirect_uri,
            state,
            code_challenge,
            code_challenge_method: "S256".to_string(),
            requested_at: Utc::now(),
        };
        *self.pending_request.lock() = Some(req.clone());
        Ok(req)
    }

    /// Local UI action: user approves the pending pairing request, issuing an auth code.
    pub fn approve_pending_pairing(&self) -> UnyResult<(String, String, String)> {
        let req = self.pending_request.lock().take().ok_or_else(|| {
            UnyError::new(
                ErrorCode::AuthPairingPending,
                Severity::Warning,
                "No pending pairing request",
                "approve_pending_pairing called with empty queue",
                "Client has not initiated authorization yet",
                "Click Test/Connect in ChatGPT first",
                false,
            )
        })?;

        let binding_id = format!("uny_bind_{}", uuid::Uuid::new_v4().simple());
        let client = PairedClient {
            binding_id: binding_id.clone(),
            client_id: req.client_id.clone(),
            client_name: req.client_name.clone(),
            redirect_uris: vec![req.redirect_uri.clone()],
            paired_at: Utc::now(),
            last_seen_at: Some(Utc::now()),
        };

        let persisted = PersistedPairing {
            client,
            active_refresh_hash: None,
            token_generation: 1,
        };
        let raw = serde_json::to_string(&persisted).unwrap();
        self.secrets.set(KEY_PAIRING_RECORD, &raw)?;
        *self.persisted.lock() = Some(persisted);

        let code = Self::gen_token("uny_code");
        self.approved_codes.lock().insert(
            code.clone(),
            IssuedAuthCode {
                code: code.clone(),
                client_id: req.client_id,
                redirect_uri: req.redirect_uri.clone(),
                code_challenge: req.code_challenge,
                expires_at: Utc::now() + Duration::minutes(5),
                used: false,
            },
        );

        Ok((req.redirect_uri, code, req.state))
    }

    /// Direct UI-assisted pairing for testing or manual OAuth-less setup: creates a paired client
    /// and returns an initial Bearer access token + binding_id.
    pub fn pair_local_direct(&self, client_name: &str) -> UnyResult<(PairedClient, String)> {
        if self.persisted.lock().is_some() {
            return Err(UnyError::new(
                ErrorCode::AuthClientAlreadyPaired,
                Severity::Warning,
                "Client already paired",
                "Cannot pair directly while binding exists",
                "Existing binding active",
                "Delete binding first",
                false,
            ));
        }

        let client = PairedClient {
            binding_id: format!("uny_bind_{}", uuid::Uuid::new_v4().simple()),
            client_id: format!("uny_cli_{}", URL_SAFE_NO_PAD.encode(Self::gen_random_bytes(16))),
            client_name: client_name.to_string(),
            redirect_uris: vec![],
            paired_at: Utc::now(),
            last_seen_at: Some(Utc::now()),
        };

        let persisted = PersistedPairing {
            client: client.clone(),
            active_refresh_hash: None,
            token_generation: 1,
        };
        let raw = serde_json::to_string(&persisted).unwrap();
        self.secrets.set(KEY_PAIRING_RECORD, &raw)?;
        *self.persisted.lock() = Some(persisted);

        let access_token = Self::gen_token("uny_at");
        let token_hash = self.hash_token(&access_token);
        self.sessions.lock().insert(
            token_hash.clone(),
            ActiveSession {
                token_hash,
                client_id: client.client_id.clone(),
                binding_id: client.binding_id.clone(),
                expires_at: Utc::now() + Duration::hours(12),
                generation: 1,
            },
        );

        Ok((client, access_token))
    }

    /// Exchanges an authorization code + PKCE code_verifier for access_token & refresh_token.
    pub fn exchange_code(
        &self,
        code: &str,
        client_id: &str,
        code_verifier: &str,
    ) -> UnyResult<(String, String, i64)> {
        let mut codes = self.approved_codes.lock();
        let entry = codes.get_mut(code).ok_or_else(|| {
            UnyError::new(
                ErrorCode::AuthUnauthorized,
                Severity::Warning,
                "Invalid authorization code",
                "Authorization code not found",
                "Expired or forged code",
                "Re-initiate OAuth pairing",
                false,
            )
        })?;

        if entry.used || entry.expires_at < Utc::now() || entry.client_id != client_id {
            return Err(UnyError::new(
                ErrorCode::AuthTokenExpired,
                Severity::Warning,
                "Authorization code expired or already used",
                "Code validation failed",
                "Replay or expired code",
                "Re-initiate OAuth pairing",
                false,
            ));
        }

        if !entry.code_challenge.is_empty() {
            let digest = Sha256::digest(code_verifier.as_bytes());
            let computed = URL_SAFE_NO_PAD.encode(digest);
            if computed != entry.code_challenge {
                return Err(UnyError::new(
                    ErrorCode::AuthUnauthorized,
                    Severity::Warning,
                    "PKCE verification failed",
                    "code_verifier does not match code_challenge",
                    "Invalid PKCE verifier",
                    "Check OAuth client PKCE implementation",
                    false,
                ));
            }
        }
        entry.used = true;
        drop(codes);

        let access_token = Self::gen_token("uny_at");
        let refresh_token = Self::gen_token("uny_rt");
        let refresh_hash = self.hash_token(&refresh_token);

        let mut p_guard = self.persisted.lock();
        let persisted = p_guard.as_mut().ok_or_else(|| {
            UnyError::new(
                ErrorCode::AuthUnauthorized,
                Severity::Warning,
                "No paired client",
                "Binding was reset",
                "Binding deleted",
                "Pair again",
                false,
            )
        })?;

        persisted.active_refresh_hash = Some(refresh_hash);
        let gen = persisted.token_generation;
        let binding_id = persisted.client.binding_id.clone();
        let raw = serde_json::to_string(persisted).unwrap();
        self.secrets.set(KEY_PAIRING_RECORD, &raw)?;

        let token_hash = self.hash_token(&access_token);
        let ttl = 3600 * 12;
        self.sessions.lock().insert(
            token_hash.clone(),
            ActiveSession {
                token_hash,
                client_id: client_id.to_string(),
                binding_id,
                expires_at: Utc::now() + Duration::seconds(ttl),
                generation: gen,
            },
        );

        Ok((access_token, refresh_token, ttl))
    }

    pub fn validate_bearer(&self, token: &str, replay_nonce: Option<&str>) -> UnyResult<PairedClient> {
        if let Some(nonce) = replay_nonce {
            let mut nonces = self.seen_nonces.lock();
            if nonces.contains(nonce) {
                return Err(UnyError::new(
                    ErrorCode::AuthReplayDetected,
                    Severity::Warning,
                    "Replay request detected",
                    format!("Duplicate nonce={nonce}"),
                    "Request with same nonce was replayed",
                    "Generate a fresh nonce per request",
                    false,
                ));
            }
            if nonces.len() > 10_000 {
                nonces.clear();
            }
            nonces.insert(nonce.to_string());
        }

        let token_hash = self.hash_token(token);
        let sessions = self.sessions.lock();
        let sess = sessions.get(&token_hash).ok_or_else(|| {
            UnyError::new(
                ErrorCode::AuthUnauthorized,
                Severity::Warning,
                "Unauthorized MCP request",
                "Bearer token unknown or revoked",
                "Client not paired or binding was reset",
                "Pair client via OAuth in UnyDesk",
                false,
            )
        })?;

        if sess.expires_at < Utc::now() {
            return Err(UnyError::new(
                ErrorCode::AuthTokenExpired,
                Severity::Warning,
                "Access token expired",
                "Bearer token past expiration",
                "Session expired",
                "Refresh OAuth token",
                true,
            ));
        }

        let mut p_guard = self.persisted.lock();
        let persisted = p_guard.as_mut().ok_or_else(|| {
            UnyError::new(
                ErrorCode::AuthUnauthorized,
                Severity::Warning,
                "Binding has been revoked",
                "No persisted pairing",
                "User deleted binding",
                "Re-pair client",
                false,
            )
        })?;

        if persisted.token_generation != sess.generation {
            return Err(UnyError::new(
                ErrorCode::AuthUnauthorized,
                Severity::Warning,
                "Token generation revoked",
                "Session belongs to a revoked binding",
                "Binding was reset",
                "Re-pair client",
                false,
            ));
        }

        persisted.client.last_seen_at = Some(Utc::now());
        Ok(persisted.client.clone())
    }

    /// UI-ONLY: Deletes the trusted client binding, revokes all tokens and active sessions,
    /// and returns UnyDesk to awaiting-pairing mode.
    pub fn reset_binding_from_ui(&self) -> UnyResult<()> {
        *self.persisted.lock() = None;
        *self.pending_request.lock() = None;
        self.approved_codes.lock().clear();
        self.sessions.lock().clear();
        self.seen_nonces.lock().clear();
        self.secrets.remove(KEY_PAIRING_RECORD)?;
        Ok(())
    }
}

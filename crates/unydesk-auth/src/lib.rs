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
    AwaitingTokenExchange,
    Paired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairingStage {
    AwaitingConnection,
    AuthRequestReceived,
    AwaitingUserApproval,
    UserApproved,
    AuthCodeIssued,
    AwaitingTokenExchange,
    TokenIssued,
    ClientAuthorized,
    McpVerified,
    ConnectionError,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedClient {
    pub binding_id: String,
    pub client_id: String,
    pub client_name: String,
    pub redirect_uris: Vec<String>,
    pub paired_at: DateTime<Utc>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub last_mcp_method: Option<String>,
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
    pub resource: Option<String>,
    pub requested_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub approved_redirect_url: Option<String>,
    pub denied: bool,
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
struct PersistedPairing {
    client: PairedClient,
    active_refresh_hash: Option<String>,
    token_generation: u64,
    #[serde(default)]
    sessions: Vec<ActiveSession>,
    #[serde(default)]
    mcp_verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RegisteredClient {
    client_id: String,
    client_name: String,
    redirect_uris: Vec<String>,
    registered_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IssuedAuthCode {
    code: String,
    client_id: String,
    client_name: String,
    redirect_uri: String,
    code_challenge: String,
    resource: Option<String>,
    expires_at: DateTime<Utc>,
    used: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthPublicState {
    pub status: PairingStatus,
    pub stage: PairingStage,
    pub stage_message: Option<String>,
    pub paired_client: Option<PairedClient>,
    pub pending_request: Option<PendingPairingRequest>,
    pub active_sessions_count: usize,
    pub mcp_verified: bool,
}

pub struct AuthManager {
    secrets: Arc<SecretStore>,
    signing_key: Vec<u8>,
    persisted: Mutex<Option<PersistedPairing>>,
    registered_clients: Mutex<HashMap<String, RegisteredClient>>,
    pending_request: Mutex<Option<PendingPairingRequest>>,
    approved_codes: Mutex<HashMap<String, IssuedAuthCode>>,
    sessions: Mutex<HashMap<String, ActiveSession>>,
    seen_nonces: Mutex<HashSet<String>>,
    stage: Mutex<(PairingStage, Option<String>)>,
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

        let mut sessions_map = HashMap::new();
        let mut initial_stage = (PairingStage::AwaitingConnection, None);
        if let Some(ref p) = persisted {
            let now = Utc::now();
            for s in &p.sessions {
                if s.expires_at > now {
                    sessions_map.insert(s.token_hash.clone(), s.clone());
                }
            }
            initial_stage = if p.mcp_verified {
                (PairingStage::McpVerified, Some("Trusted client restored from DPAPI".to_string()))
            } else {
                (PairingStage::ClientAuthorized, Some("Client credentials restored".to_string()))
            };
        }

        Ok(Self {
            secrets,
            signing_key,
            persisted: Mutex::new(persisted),
            registered_clients: Mutex::new(HashMap::new()),
            pending_request: Mutex::new(None),
            approved_codes: Mutex::new(HashMap::new()),
            sessions: Mutex::new(sessions_map),
            seen_nonces: Mutex::new(HashSet::new()),
            stage: Mutex::new(initial_stage),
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

    fn set_stage(&self, stage: PairingStage, msg: Option<String>) {
        *self.stage.lock() = (stage, msg);
    }

    pub fn public_state(&self) -> AuthPublicState {
        let p = self.persisted.lock();
        let mut pending_guard = self.pending_request.lock();
        if let Some(ref req) = *pending_guard {
            if req.expires_at < Utc::now() && req.approved_redirect_url.is_none() {
                *pending_guard = None;
                if p.is_none() {
                    self.set_stage(PairingStage::AwaitingConnection, Some("Previous pairing request expired".to_string()));
                }
            }
        }
        let pending = pending_guard.clone();
        drop(pending_guard);

        let now = Utc::now();
        let active_sessions_count = self
            .sessions
            .lock()
            .values()
            .filter(|s| s.expires_at > now)
            .count();

        let status = if p.is_some() {
            PairingStatus::Paired
        } else if let Some(ref req) = pending {
            if req.approved_redirect_url.is_some() {
                PairingStatus::AwaitingTokenExchange
            } else {
                PairingStatus::PendingApproval
            }
        } else {
            PairingStatus::Unpaired
        };

        let (stage, stage_message) = self.stage.lock().clone();

        AuthPublicState {
            status,
            stage,
            stage_message,
            paired_client: p.as_ref().map(|x| x.client.clone()),
            pending_request: pending,
            active_sessions_count,
            mcp_verified: p.as_ref().map_or(false, |x| x.mcp_verified),
        }
    }

    /// OAuth 2.0 Dynamic Client Registration (RFC 7591).
    pub fn register_client(&self, client_name: String, redirect_uris: Vec<String>) -> UnyResult<PairedClient> {
        if self.persisted.lock().is_some() {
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

        let client_id = format!("uny_cli_{}", URL_SAFE_NO_PAD.encode(Self::gen_random_bytes(16)));
        let name = if client_name.trim().is_empty() {
            "ChatGPT MCP Client".to_string()
        } else {
            client_name.trim().to_string()
        };

        self.registered_clients.lock().insert(
            client_id.clone(),
            RegisteredClient {
                client_id: client_id.clone(),
                client_name: name.clone(),
                redirect_uris: redirect_uris.clone(),
                registered_at: Utc::now(),
            },
        );

        self.set_stage(
            PairingStage::AuthRequestReceived,
            Some(format!("Client registered: {name}")),
        );

        Ok(PairedClient {
            binding_id: format!("pending_{}", uuid::Uuid::new_v4().simple()),
            client_id,
            client_name: name,
            redirect_uris,
            paired_at: Utc::now(),
            last_seen_at: None,
            last_mcp_method: None,
        })
    }

    /// Initiates OAuth authorization request; requires local user confirmation in UI.
    /// Does NOT mark the client as paired yet.
    pub fn start_authorization(
        &self,
        client_id: String,
        client_name: String,
        redirect_uri: String,
        state: String,
        code_challenge: String,
        code_challenge_method: String,
        resource: Option<String>,
    ) -> UnyResult<PendingPairingRequest> {
        if let Some(existing) = self.persisted.lock().as_ref() {
            if existing.client.client_id != client_id {
                self.set_stage(
                    PairingStage::ConnectionError,
                    Some("Rejected: another trusted client is already paired".to_string()),
                );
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

        if redirect_uri.is_empty() || (!redirect_uri.starts_with("https://") && !redirect_uri.starts_with("http://127.0.0.1") && !redirect_uri.starts_with("http://localhost")) {
            return Err(UnyError::new(
                ErrorCode::AuthUnauthorized,
                Severity::Warning,
                "Invalid redirect_uri",
                format!("redirect_uri={redirect_uri}"),
                "redirect_uri must be HTTPS or loopback",
                "Verify OAuth client configuration",
                false,
            ));
        }

        // Validate against registered redirect_uris if the client registered via RFC 7591
        let resolved_name = if let Some(reg) = self.registered_clients.lock().get(&client_id) {
            if !reg.redirect_uris.is_empty() && !reg.redirect_uris.iter().any(|u| u == &redirect_uri) {
                return Err(UnyError::new(
                    ErrorCode::AuthUnauthorized,
                    Severity::Warning,
                    "redirect_uri does not match registered client",
                    format!("redirect_uri={redirect_uri}"),
                    "Possible open-redirect or mismatched OAuth client",
                    "Use registered redirect_uri",
                    false,
                ));
            }
            reg.client_name.clone()
        } else if client_name.trim().is_empty() {
            "ChatGPT".to_string()
        } else {
            client_name
        };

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

        let now = Utc::now();
        let req = PendingPairingRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            client_id,
            client_name: resolved_name,
            redirect_uri,
            state,
            code_challenge,
            code_challenge_method: "S256".to_string(),
            resource,
            requested_at: now,
            expires_at: now + Duration::minutes(5),
            approved_redirect_url: None,
            denied: false,
        };
        *self.pending_request.lock() = Some(req.clone());
        self.set_stage(
            PairingStage::AwaitingUserApproval,
            Some("Waiting for user approval in UnyDesk".to_string()),
        );
        Ok(req)
    }

    /// Local UI action: user approves the pending pairing request.
    /// Issues a one-time authorization code and stores the redirect URL for the waiting browser page.
    /// Does NOT persist `Paired` until `/oauth/token` actually exchanges the code!
    pub fn approve_pending_pairing(&self) -> UnyResult<(String, String, String)> {
        let mut pending_guard = self.pending_request.lock();
        let req = pending_guard.as_mut().ok_or_else(|| {
            UnyError::new(
                ErrorCode::AuthPairingPending,
                Severity::Warning,
                "No pending pairing request",
                "approve_pending_pairing called with empty queue",
                "Client has not initiated authorization yet or request expired",
                "Initiate connection in ChatGPT first",
                false,
            )
        })?;

        if req.expires_at < Utc::now() {
            *pending_guard = None;
            self.set_stage(PairingStage::ConnectionError, Some("Authorization request expired".to_string()));
            return Err(UnyError::new(
                ErrorCode::AuthTokenExpired,
                Severity::Warning,
                "Pending authorization request expired",
                "Request older than 5 minutes",
                "User did not confirm in time",
                "Retry connecting in ChatGPT",
                true,
            ));
        }

        self.set_stage(PairingStage::UserApproved, Some("User approved pairing".to_string()));

        let code = Self::gen_token("uny_code");
        self.approved_codes.lock().insert(
            code.clone(),
            IssuedAuthCode {
                code: code.clone(),
                client_id: req.client_id.clone(),
                client_name: req.client_name.clone(),
                redirect_uri: req.redirect_uri.clone(),
                code_challenge: req.code_challenge.clone(),
                resource: req.resource.clone(),
                expires_at: Utc::now() + Duration::minutes(5),
                used: false,
            },
        );

        let sep = if req.redirect_uri.contains('?') { '&' } else { '?' };
        let redirect_url = if req.state.is_empty() {
            format!("{}{sep}code={}", req.redirect_uri, urlencoding_simple(&code))
        } else {
            format!(
                "{}{sep}code={}&state={}",
                req.redirect_uri,
                urlencoding_simple(&code),
                urlencoding_simple(&req.state)
            )
        };
        req.approved_redirect_url = Some(redirect_url.clone());

        self.set_stage(
            PairingStage::AwaitingTokenExchange,
            Some("Authorization code issued; redirecting browser to ChatGPT".to_string()),
        );

        Ok((req.redirect_uri.clone(), code, req.state.clone()))
    }

    pub fn deny_pending_pairing(&self) {
        if let Some(ref mut req) = *self.pending_request.lock() {
            req.denied = true;
        }
        self.set_stage(PairingStage::AwaitingConnection, Some("Pairing request cancelled by user".to_string()));
    }

    pub fn clear_pending_pairing(&self) {
        *self.pending_request.lock() = None;
        if self.persisted.lock().is_none() {
            self.set_stage(PairingStage::AwaitingConnection, None);
        }
    }

    /// Polled by the waiting `/oauth/authorize` browser page.
    pub fn check_authorization_status(&self, request_id: &str) -> serde_json::Value {
        let mut guard = self.pending_request.lock();
        let Some(ref req) = *guard else {
            return serde_json::json!({ "status": "not_found" });
        };
        if req.request_id != request_id {
            return serde_json::json!({ "status": "not_found" });
        }
        if req.denied {
            let ruri = req.redirect_uri.clone();
            let st = req.state.clone();
            *guard = None;
            let sep = if ruri.contains('?') { '&' } else { '?' };
            let err_url = format!("{ruri}{sep}error=access_denied&state={}", urlencoding_simple(&st));
            return serde_json::json!({ "status": "denied", "redirect_url": err_url });
        }
        if req.expires_at < Utc::now() && req.approved_redirect_url.is_none() {
            *guard = None;
            return serde_json::json!({ "status": "expired" });
        }
        if let Some(ref url) = req.approved_redirect_url {
            return serde_json::json!({ "status": "approved", "redirect_url": url });
        }
        serde_json::json!({ "status": "pending" })
    }

    /// Direct UI-assisted pairing for local/manual testing.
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
            last_mcp_method: None,
        };

        let access_token = Self::gen_token("uny_at");
        let token_hash = self.hash_token(&access_token);
        let sess = ActiveSession {
            token_hash: token_hash.clone(),
            client_id: client.client_id.clone(),
            binding_id: client.binding_id.clone(),
            expires_at: Utc::now() + Duration::days(7),
            generation: 1,
        };

        let persisted = PersistedPairing {
            client: client.clone(),
            active_refresh_hash: None,
            token_generation: 1,
            sessions: vec![sess.clone()],
            mcp_verified: false,
        };
        let raw = serde_json::to_string(&persisted).unwrap();
        self.secrets.set(KEY_PAIRING_RECORD, &raw)?;
        *self.persisted.lock() = Some(persisted);
        self.sessions.lock().insert(token_hash, sess);
        self.set_stage(PairingStage::ClientAuthorized, Some("Direct local token issued".to_string()));

        Ok((client, access_token))
    }

    /// Exchanges an authorization code + PKCE code_verifier for access_token & refresh_token.
    /// This is where the client actually becomes Paired & persisted to DPAPI.
    pub fn exchange_code(
        &self,
        code: &str,
        client_id: Option<&str>,
        redirect_uri: Option<&str>,
        code_verifier: &str,
    ) -> UnyResult<(String, String, i64)> {
        let mut codes = self.approved_codes.lock();
        let entry = codes.get_mut(code).ok_or_else(|| {
            self.set_stage(PairingStage::ConnectionError, Some("Invalid authorization code".to_string()));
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

        if entry.used || entry.expires_at < Utc::now() {
            self.set_stage(PairingStage::ConnectionError, Some("Authorization code expired or reused".to_string()));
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

        if let Some(cid) = client_id {
            if !cid.is_empty() && cid != entry.client_id {
                return Err(UnyError::new(
                    ErrorCode::AuthUnauthorized,
                    Severity::Warning,
                    "client_id mismatch",
                    format!("expected={}, got={cid}", entry.client_id),
                    "Token request client_id does not match authorization request",
                    "Check OAuth client configuration",
                    false,
                ));
            }
        }

        if let Some(ruri) = redirect_uri {
            if !ruri.is_empty() && ruri != entry.redirect_uri {
                return Err(UnyError::new(
                    ErrorCode::AuthUnauthorized,
                    Severity::Warning,
                    "redirect_uri mismatch",
                    format!("expected={}, got={ruri}", entry.redirect_uri),
                    "Token request redirect_uri does not match authorization request",
                    "Check OAuth client configuration",
                    false,
                ));
            }
        }

        if !entry.code_challenge.is_empty() {
            let digest = Sha256::digest(code_verifier.as_bytes());
            let computed = URL_SAFE_NO_PAD.encode(digest);
            if computed != entry.code_challenge {
                self.set_stage(PairingStage::ConnectionError, Some("PKCE S256 verification failed".to_string()));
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
        let bound_client_id = entry.client_id.clone();
        let bound_client_name = entry.client_name.clone();
        let bound_redirect_uri = entry.redirect_uri.clone();
        drop(codes);

        // Clear pending request now that code is exchanged
        *self.pending_request.lock() = None;

        let access_token = Self::gen_token("uny_at");
        let refresh_token = Self::gen_token("uny_rt");
        let refresh_hash = self.hash_token(&refresh_token);
        let token_hash = self.hash_token(&access_token);
        let ttl = 3600 * 24 * 7; // 7 days access token, auto-persisted across restarts

        let mut p_guard = self.persisted.lock();
        let (binding_id, gen) = if let Some(ref mut existing) = *p_guard {
            existing.active_refresh_hash = Some(refresh_hash);
            existing.client.last_seen_at = Some(Utc::now());
            (existing.client.binding_id.clone(), existing.token_generation)
        } else {
            let binding_id = format!("uny_bind_{}", uuid::Uuid::new_v4().simple());
            let client = PairedClient {
                binding_id: binding_id.clone(),
                client_id: bound_client_id.clone(),
                client_name: bound_client_name,
                redirect_uris: vec![bound_redirect_uri],
                paired_at: Utc::now(),
                last_seen_at: Some(Utc::now()),
                last_mcp_method: None,
            };
            *p_guard = Some(PersistedPairing {
                client,
                active_refresh_hash: Some(refresh_hash),
                token_generation: 1,
                sessions: Vec::new(),
                mcp_verified: false,
            });
            (binding_id, 1)
        };

        let sess = ActiveSession {
            token_hash: token_hash.clone(),
            client_id: bound_client_id,
            binding_id,
            expires_at: Utc::now() + Duration::seconds(ttl),
            generation: gen,
        };

        self.sessions.lock().insert(token_hash, sess.clone());
        if let Some(ref mut persisted) = *p_guard {
            persisted.sessions.retain(|s| s.expires_at > Utc::now());
            persisted.sessions.push(sess);
            let raw = serde_json::to_string(persisted).unwrap();
            self.secrets.set(KEY_PAIRING_RECORD, &raw)?;
        }

        self.set_stage(
            PairingStage::ClientAuthorized,
            Some("OAuth access token issued; awaiting first MCP call".to_string()),
        );

        Ok((access_token, refresh_token, ttl))
    }

    /// Exchanges a valid refresh_token for a new access_token & rotated refresh_token.
    pub fn refresh_access_token(&self, refresh_token: &str, client_id: Option<&str>) -> UnyResult<(String, String, i64)> {
        let incoming_hash = self.hash_token(refresh_token);
        let mut p_guard = self.persisted.lock();
        let persisted = p_guard.as_mut().ok_or_else(|| {
            UnyError::new(
                ErrorCode::AuthUnauthorized,
                Severity::Warning,
                "No paired client",
                "Binding does not exist",
                "Not paired or binding was revoked",
                "Pair client again",
                false,
            )
        })?;

        if persisted.active_refresh_hash.as_deref() != Some(&incoming_hash) {
            return Err(UnyError::new(
                ErrorCode::AuthUnauthorized,
                Severity::Warning,
                "Invalid refresh token",
                "Refresh token hash mismatch",
                "Token rotated or revoked",
                "Re-authorize client",
                false,
            ));
        }

        if let Some(cid) = client_id {
            if !cid.is_empty() && cid != persisted.client.client_id {
                return Err(UnyError::new(
                    ErrorCode::AuthUnauthorized,
                    Severity::Warning,
                    "client_id mismatch on refresh",
                    format!("expected={}, got={cid}", persisted.client.client_id),
                    "Invalid client_id",
                    "Check OAuth client",
                    false,
                ));
            }
        }

        let new_access = Self::gen_token("uny_at");
        let new_refresh = Self::gen_token("uny_rt");
        let new_refresh_hash = self.hash_token(&new_refresh);
        let new_access_hash = self.hash_token(&new_access);
        let ttl = 3600 * 24 * 7;

        let sess = ActiveSession {
            token_hash: new_access_hash.clone(),
            client_id: persisted.client.client_id.clone(),
            binding_id: persisted.client.binding_id.clone(),
            expires_at: Utc::now() + Duration::seconds(ttl),
            generation: persisted.token_generation,
        };

        persisted.active_refresh_hash = Some(new_refresh_hash);
        persisted.client.last_seen_at = Some(Utc::now());
        persisted.sessions.retain(|s| s.expires_at > Utc::now());
        persisted.sessions.push(sess.clone());

        self.sessions.lock().insert(new_access_hash, sess);
        let raw = serde_json::to_string(persisted).unwrap();
        self.secrets.set(KEY_PAIRING_RECORD, &raw)?;

        Ok((new_access, new_refresh, ttl))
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
        let sess_gen = sess.generation;
        drop(sessions);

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

        if persisted.token_generation != sess_gen {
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

    pub fn mark_mcp_verified(&self, method: &str) {
        let mut p_guard = self.persisted.lock();
        if let Some(ref mut persisted) = *p_guard {
            let changed = !persisted.mcp_verified;
            persisted.mcp_verified = true;
            persisted.client.last_seen_at = Some(Utc::now());
            persisted.client.last_mcp_method = Some(method.to_string());
            if changed {
                if let Ok(raw) = serde_json::to_string(persisted) {
                    let _ = self.secrets.set(KEY_PAIRING_RECORD, &raw);
                }
            }
        }
        self.set_stage(
            PairingStage::McpVerified,
            Some(format!("Verified via MCP method: {method}")),
        );
    }

    /// UI-ONLY: Deletes the trusted client binding, revokes all tokens and active sessions,
    /// and returns UnyDesk to awaiting-pairing mode.
    pub fn reset_binding_from_ui(&self) -> UnyResult<()> {
        *self.persisted.lock() = None;
        *self.pending_request.lock() = None;
        self.registered_clients.lock().clear();
        self.approved_codes.lock().clear();
        self.sessions.lock().clear();
        self.seen_nonces.lock().clear();
        self.secrets.remove(KEY_PAIRING_RECORD)?;
        self.set_stage(PairingStage::AwaitingConnection, Some("Binding deleted by user".to_string()));
        Ok(())
    }
}

fn urlencoding_simple(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

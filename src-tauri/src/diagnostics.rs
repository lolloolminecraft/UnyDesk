use serde::{Deserialize, Serialize};
use std::net::ToSocketAddrs;
use std::sync::Arc;
use unydesk_mcp::McpServices;
use unydesk_tunnel::{TunnelManager, TunnelState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticItem {
    pub id: String,
    pub name: String,
    pub status: CheckStatus,
    pub summary: String,
    pub remediation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticsReport {
    pub generated_at: String,
    pub version: String,
    pub overall_ok: bool,
    pub items: Vec<DiagnosticItem>,
    pub plain_text_report: String,
}

pub async fn run_full_diagnostics(svc: &Arc<McpServices>, mcp_running: bool, mcp_port: u16) -> DiagnosticsReport {
    let mut items = Vec::new();
    let cfg = svc.ctx.config.lock().clone();

    // 1. Core & Data Dir
    let writable = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .open(svc.ctx.paths.temp_dir.join(".diag_probe"))
        .is_ok();
    let _ = std::fs::remove_file(svc.ctx.paths.temp_dir.join(".diag_probe"));
    items.push(DiagnosticItem {
        id: "core_data_dir".into(),
        name: "Core & Data Directory".into(),
        status: if writable { CheckStatus::Ok } else { CheckStatus::Error },
        summary: format!(
            "{} ({})",
            svc.ctx.paths.data_dir.display(),
            if svc.ctx.paths.is_portable { "Portable" } else { "Installed" }
        ),
        remediation: if writable { None } else { Some("Check folder write permissions".into()) },
    });

    // 2. DPAPI SecretStore
    let dpapi_ok = svc.ctx.secrets.set("diag.probe", "ok").is_ok()
        && svc.ctx.secrets.remove("diag.probe").is_ok();
    items.push(DiagnosticItem {
        id: "dpapi".into(),
        name: "Windows DPAPI Secret Store".into(),
        status: if dpapi_ok { CheckStatus::Ok } else { CheckStatus::Error },
        summary: if dpapi_ok { "DPAPI encryption/decryption healthy".into() } else { "DPAPI test failed".into() },
        remediation: if dpapi_ok { None } else { Some("Check Windows user profile DPAPI keys (UNY-CORE-0004)".into()) },
    });

    // 3. Local MCP Server & Port
    let http = reqwest::Client::builder()
        .user_agent("UnyDesk-Diag/1.1")
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap();

    let local_health_url = format!("http://127.0.0.1:{mcp_port}/health");
    let local_ok = match http.get(&local_health_url).send().await {
        Ok(r) if r.status().is_success() => true,
        _ => false,
    };
    items.push(DiagnosticItem {
        id: "local_mcp".into(),
        name: "Local MCP HTTP Server".into(),
        status: if mcp_running && local_ok { CheckStatus::Ok } else { CheckStatus::Error },
        summary: if local_ok {
            format!("Listening on 127.0.0.1:{mcp_port} (/health 200 OK)")
        } else {
            format!("127.0.0.1:{mcp_port} unreachable (port conflict or stopped)")
        },
        remediation: if local_ok {
            None
        } else {
            Some("Start MCP server or change local_mcp_port if 37420 is occupied by another process".into())
        },
    });

    // 4. Cloudflared binary & version & external services
    let t_status = svc.tunnel.status();
    items.push(DiagnosticItem {
        id: "cloudflared_bin".into(),
        name: "cloudflared Binary".into(),
        status: if t_status.binary_present { CheckStatus::Ok } else { CheckStatus::Warn },
        summary: if t_status.binary_present {
            format!(
                "Present ({})",
                t_status.binary_version.clone().unwrap_or_else(|| "version unknown".into())
            )
        } else {
            "cloudflared.exe not found".into()
        },
        remediation: if t_status.binary_present { None } else { Some("Click 'Download cloudflared' in UnyDesk".into()) },
    });

    if !t_status.external_cloudflared_services.is_empty() {
        items.push(DiagnosticItem {
            id: "external_cf_services".into(),
            name: "Existing System Cloudflared Services".into(),
            status: CheckStatus::Ok,
            summary: format!(
                "Detected {} external service(s): {} (isolated; UnyDesk runs its own process without conflict)",
                t_status.external_cloudflared_services.len(),
                t_status.external_cloudflared_services.join(", ")
            ),
            remediation: None,
        });
    }

    // 5. Owned Tunnel Process
    let tun_ok = t_status.state == TunnelState::Connected && t_status.owned_pid.is_some();
    items.push(DiagnosticItem {
        id: "tunnel_process".into(),
        name: "UnyDesk Tunnel Process".into(),
        status: if tun_ok {
            CheckStatus::Ok
        } else if t_status.state == TunnelState::Registering || t_status.state == TunnelState::Reconnecting {
            CheckStatus::Warn
        } else {
            CheckStatus::Error
        },
        summary: format!(
            "state={:?}, pid={}, registered_conns={}",
            t_status.state,
            t_status.owned_pid.map_or("none".into(), |p| p.to_string()),
            t_status.registered_connections
        ),
        remediation: if tun_ok {
            None
        } else {
            Some("Verify Tunnel Token & Hostname, then click Start Tunnel".into())
        },
    });

    // 6. Hostname validation & DNS
    let host = cfg.tunnel.hostname.clone();
    let host_valid = TunnelManager::validate_hostname(&host);
    let dns_ok = if host_valid.is_ok() {
        (host.as_str(), 443u16).to_socket_addrs().is_ok()
    } else {
        false
    };
    items.push(DiagnosticItem {
        id: "dns".into(),
        name: "Hostname & Public DNS".into(),
        status: if dns_ok { CheckStatus::Ok } else { CheckStatus::Error },
        summary: match &host_valid {
            Err(e) => e.message.clone(),
            Ok(h) if dns_ok => format!("DNS resolved {h}"),
            Ok(h) => format!("DNS resolution failed for {h}"),
        },
        remediation: if dns_ok {
            None
        } else {
            Some("Ensure Public Hostname is a valid Cloudflare DNS domain (e.g. unydesk.primegate.kz)".into())
        },
    });

    // 7. Public HTTPS /health, OAuth metadata, and /mcp 401 check
    if dns_ok {
        let pub_chk = svc.tunnel.check_public_endpoint().await;
        items.push(DiagnosticItem {
            id: "public_https".into(),
            name: "Public HTTPS Endpoint (/health)".into(),
            status: if pub_chk.reachable { CheckStatus::Ok } else { CheckStatus::Error },
            summary: pub_chk.diagnosis,
            remediation: if pub_chk.reachable {
                None
            } else {
                Some("Ensure tunnel is Connected and Cloudflare Public Hostname points to http://127.0.0.1:<port>".into())
            },
        });

        let meta_url = format!("https://{host}/.well-known/oauth-protected-resource/mcp");
        let meta_ok = match http.get(&meta_url).send().await {
            Ok(r) if r.status().is_success() => {
                let txt = r.text().await.unwrap_or_default();
                txt.contains(&format!("https://{host}/mcp"))
            }
            _ => false,
        };
        items.push(DiagnosticItem {
            id: "oauth_metadata".into(),
            name: "OAuth 2.1 Discovery Metadata".into(),
            status: if meta_ok { CheckStatus::Ok } else { CheckStatus::Error },
            summary: if meta_ok {
                format!("Valid external HTTPS metadata at {meta_url}")
            } else {
                format!("OAuth metadata missing or mismatched at {meta_url}")
            },
            remediation: if meta_ok { None } else { Some("Verify Cloudflare forwards /.well-known/* to UnyDesk".into()) },
        });

        let mcp_url = format!("https://{host}/mcp");
        let auth_challenge_ok = match http
            .post(&mcp_url)
            .json(&serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize"}))
            .send()
            .await
        {
            Ok(r) => r.status().as_u16() == 401 && r.headers().contains_key("www-authenticate"),
            Err(_) => false,
        };
        items.push(DiagnosticItem {
            id: "mcp_auth_challenge".into(),
            name: "Public MCP Endpoint Auth Challenge".into(),
            status: if auth_challenge_ok { CheckStatus::Ok } else { CheckStatus::Warn },
            summary: if auth_challenge_ok {
                "Returns HTTP 401 with WWW-Authenticate resource_metadata for unauthenticated requests".into()
            } else {
                "Did not receive expected HTTP 401 + WWW-Authenticate from public /mcp".into()
            },
            remediation: None,
        });
    }

    // 8. OAuth Pairing State
    let auth_state = svc.auth.public_state();
    items.push(DiagnosticItem {
        id: "oauth_pairing".into(),
        name: "Trusted Client & OAuth Pairing".into(),
        status: if auth_state.mcp_verified {
            CheckStatus::Ok
        } else {
            CheckStatus::Warn
        },
        summary: format!(
            "status={:?}, stage={:?}, active_sessions={}, last_method={}",
            auth_state.status,
            auth_state.stage,
            auth_state.active_sessions_count,
            auth_state
                .paired_client
                .as_ref()
                .and_then(|c| c.last_mcp_method.clone())
                .unwrap_or_else(|| "none".into())
        ),
        remediation: if auth_state.mcp_verified {
            None
        } else {
            Some("Connect UnyDesk in ChatGPT and approve pairing when prompted".into())
        },
    });

    let overall_ok = items.iter().all(|i| i.status != CheckStatus::Error);
    let now = chrono::Utc::now().to_rfc3339();
    let mut report_lines = vec![
        format!("UnyDesk Diagnostics Report (v{}) - {}", env!("CARGO_PKG_VERSION"), now),
        format!("Overall: {}", if overall_ok { "PASS" } else { "ISSUES DETECTED" }),
        String::new(),
    ];
    for it in &items {
        let tag = match it.status {
            CheckStatus::Ok => "OK",
            CheckStatus::Warn => "WARN",
            CheckStatus::Error => "ERR",
        };
        report_lines.push(format!("[{tag}] {}: {}", it.name, it.summary));
        if let Some(ref rem) = it.remediation {
            report_lines.push(format!("     Fix: {rem}"));
        }
    }

    DiagnosticsReport {
        generated_at: now,
        version: env!("CARGO_PKG_VERSION").to_string(),
        overall_ok,
        items,
        plain_text_report: report_lines.join("\n"),
    }
}

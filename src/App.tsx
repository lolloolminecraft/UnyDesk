import React, { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  Activity,
  Monitor,
  Eye,
  Globe,
  Terminal as TermIcon,
  FileText,
  Shield,
  DownloadCloud,
  Settings as SettingsIcon,
  Play,
  Pause,
  Square,
  Power,
  Copy,
  Check,
  Trash2,
  RefreshCw,
  Stethoscope,
  Compass,
} from 'lucide-react';
import { dict } from './i18n/translations';
import type {
  AppConfig,
  BrowserStatus,
  CliSessionRecord,
  DashboardState,
  DiagnosticsReport,
  LogEntry,
  VisionCaptureRecord,
  WindowInfo,
} from './types';

type TabId =
  | 'home'
  | 'wizard'
  | 'diagnostics'
  | 'desktop'
  | 'vision'
  | 'browser'
  | 'terminal'
  | 'logs'
  | 'security'
  | 'updates'
  | 'settings';

export default function App() {
  const [tab, setTab] = useState<TabId>('home');
  const [dash, setDash] = useState<DashboardState | null>(null);
  const [cfg, setCfg] = useState<AppConfig | null>(null);
  const [windows, setWindows] = useState<WindowInfo[]>([]);
  const [visionHist, setVisionHist] = useState<VisionCaptureRecord[]>([]);
  const [browser, setBrowser] = useState<BrowserStatus | null>(null);
  const [cliHist, setCliHist] = useState<CliSessionRecord[]>([]);
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [diag, setDiag] = useState<DiagnosticsReport | null>(null);
  const [diagRunning, setDiagRunning] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  // Inputs
  const [cfId, setCfId] = useState('');
  const [cfHost, setCfHost] = useState('');
  const [cfToken, setCfToken] = useState('');
  const [copied, setCopied] = useState(false);
  const [diagCopied, setDiagCopied] = useState(false);
  const [portInput, setPortInput] = useState('');

  const [wsCmd, setWsCmd] = useState('notepad.exe');
  const [brwUrl, setBrwUrl] = useState('https://example.com');
  const [cliShell, setCliShell] = useState('powershell');
  const [cliCmd, setCliCmd] = useState('$PSVersionTable.PSVersion');
  const [logFilter, setLogFilter] = useState('');
  const [logCat, setLogCat] = useState('');
  const [updStatus, setUpdStatus] = useState<{
    current_version: string;
    downloaded_path?: string | null;
    download_progress_percent?: number;
    has_backup: boolean;
    available_version: { version: string; notes: string } | null;
  } | null>(null);

  const lang = cfg?.language ?? 'ru';
  const t = dict[lang];

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', cfg?.theme ?? 'dark');
  }, [cfg?.theme]);

  const refreshBusy = useRef(false);
  const refreshAll = async () => {
    if (refreshBusy.current) return;
    refreshBusy.current = true;
    try {
      const d = await invoke<DashboardState>('get_dashboard_state');
      setDash(d);
      setCfHost(old => old || d.tunnel.hostname || '');
      setCfId(old => old || d.tunnel.tunnel_id || '');
      if (d.mcp_port) setPortInput(old => old || String(d.mcp_port));
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      refreshBusy.current = false;
    }
  };

  useEffect(() => {
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      if (cancelled) return;
      if (!document.hidden) await refreshAll();
      if (!cancelled) timer = setTimeout(poll, document.hidden ? 15000 : 5000);
    };
    void poll();
    invoke<AppConfig>('get_config').then(setCfg).catch(() => {});
    return () => { cancelled = true; clearTimeout(timer); };
  }, []);

  useEffect(() => {
    if (tab === 'desktop') {
      invoke<WindowInfo[]>('ws_list_windows').then(setWindows).catch(() => {});
    } else if (tab === 'vision') {
      invoke<VisionCaptureRecord[]>('vision_history').then(setVisionHist).catch(() => {});
    } else if (tab === 'browser') {
      invoke<BrowserStatus>('browser_status').then(setBrowser).catch(() => {});
    } else if (tab === 'terminal') {
      invoke<CliSessionRecord[]>('cli_history').then(setCliHist).catch(() => {});
    } else if (tab === 'logs') {
      invoke<LogEntry[]>('get_logs', { category: logCat || null, limit: 200 }).then(setLogs).catch(() => {});
    } else if (tab === 'updates') {
      invoke('update_status').then((u: unknown) => setUpdStatus(u as never)).catch(() => {});
    }
  }, [tab, logCat]);

  const navItems: { id: TabId; label: string; icon: React.ReactNode }[] = [
    { id: 'home', label: t.nav.home, icon: <Activity size={16} strokeWidth={1.6} /> },
    { id: 'wizard', label: t.nav.wizard, icon: <Compass size={16} strokeWidth={1.6} /> },
    { id: 'diagnostics', label: t.nav.diagnostics, icon: <Stethoscope size={16} strokeWidth={1.6} /> },
    { id: 'desktop', label: t.nav.desktop, icon: <Monitor size={16} strokeWidth={1.6} /> },
    { id: 'vision', label: t.nav.vision, icon: <Eye size={16} strokeWidth={1.6} /> },
    { id: 'browser', label: t.nav.browser, icon: <Globe size={16} strokeWidth={1.6} /> },
    { id: 'terminal', label: t.nav.terminal, icon: <TermIcon size={16} strokeWidth={1.6} /> },
    { id: 'logs', label: t.nav.logs, icon: <FileText size={16} strokeWidth={1.6} /> },
    { id: 'security', label: t.nav.security, icon: <Shield size={16} strokeWidth={1.6} /> },
    { id: 'updates', label: t.nav.updates, icon: <DownloadCloud size={16} strokeWidth={1.6} /> },
    { id: 'settings', label: t.nav.settings, icon: <SettingsIcon size={16} strokeWidth={1.6} /> },
  ];

  const runSafe = async (fn: () => Promise<void>) => {
    setErrorMsg(null);
    try {
      await fn();
      await refreshAll();
    } catch (e) {
      setErrorMsg(String(e));
    }
  };

  const runDiag = async () => {
    setDiagRunning(true);
    setErrorMsg(null);
    try {
      const rep = await invoke<DiagnosticsReport>('run_diagnostics');
      setDiag(rep);
      await refreshAll();
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setDiagRunning(false);
    }
  };

  const tunnelDot = (s: string) => {
    if (s === 'connected') return 'dot-ok';
    if (s === 'error') return 'dot-err';
    if (s === 'starting' || s === 'registering' || s === 'reconnecting' || s === 'downloading') return 'dot-warn';
    return 'dot-err';
  };

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand-row">
          <svg width="24" height="24" viewBox="0 0 64 64" fill="none">
            <rect x="2" y="2" width="60" height="60" rx="14" fill="#14171C" stroke="#2D333F" strokeWidth="2" />
            <rect x="13" y="15" width="38" height="34" rx="4" stroke="#2563EB" strokeWidth="4" />
            <path d="M25 24L42 32L32.5 34.8L29.5 44L25 24Z" fill="#2563EB" />
          </svg>
          <div>
            <div className="brand-title">UnyDesk</div>
            <div className="brand-meta mono">
              v{dash?.version ?? '2.0.0'} {dash?.is_portable ? '· Portable' : ''}
            </div>
          </div>
        </div>

        <nav className="nav-list">
          {navItems.map((n) => (
            <button
              key={n.id}
              className={`nav-item ${tab === n.id ? 'active' : ''}`}
              onClick={() => setTab(n.id)}
            >
              {n.icon}
              <span>{n.label}</span>
            </button>
          ))}
        </nav>

        <button
          className="btn btn-danger"
          style={{ justifyContent: 'center' }}
          onClick={() => invoke('quit_app_completely')}
        >
          <Power size={14} strokeWidth={1.6} />
          <span>{t.actions.quit}</span>
        </button>
      </aside>

      <div className="main-area">
        <header className="topbar">
          <div className="topbar-title">{navItems.find((i) => i.id === tab)?.label}</div>
          <div className="topbar-actions">
            <button className="btn btn-primary" onClick={() => runSafe(() => invoke('start_all'))}>
              <Play size={13} /> {t.actions.startAll}
            </button>
            <button className="btn" onClick={() => runSafe(() => invoke('set_agent_state', { newState: 'paused' }))}>
              <Pause size={13} /> {t.actions.pause}
            </button>
            <button className="btn" onClick={() => runSafe(() => invoke('stop_all'))}>
              <Square size={13} /> {t.actions.stopAll}
            </button>
          </div>
        </header>

        <main className="content">
          {errorMsg && (
            <div className="panel" style={{ borderColor: 'var(--err)' }}>
              <div className="row-inline" style={{ justifyContent: 'space-between' }}>
                <span style={{ color: 'var(--err)' }}>{errorMsg}</span>
                <button className="btn" onClick={() => setErrorMsg(null)}>OK</button>
              </div>
            </div>
          )}

          {dash?.auth.pending_request && !dash.auth.pending_request.approved_redirect_url && (
            <div className="panel" style={{ borderColor: 'var(--accent)' }}>
              <div className="panel-header">
                <div>
                  <div className="panel-title">OAuth Authorization Request</div>
                  <div className="stat-sub mono">
                    Client: {dash.auth.pending_request.client_name} ({dash.auth.pending_request.client_id})
                  </div>
                </div>
                <div className="row-inline">
                  <button className="btn btn-primary" onClick={() => runSafe(() => invoke('approve_pairing'))}>
                    {t.actions.approve}
                  </button>
                  <button className="btn btn-danger" onClick={() => runSafe(() => invoke('deny_pairing'))}>
                    {t.actions.deny}
                  </button>
                </div>
              </div>
            </div>
          )}

          {tab === 'home' && dash && (
            <>
              <div className="grid-4">
                <div className="panel">
                  <div className="stat-label">{t.home.agentState}</div>
                  <div className="stat-value">
                    <span className={`status-dot ${dash.agent_state === 'running' ? 'dot-ok' : dash.agent_state === 'paused' ? 'dot-warn' : 'dot-err'}`} />
                    {dash.agent_state}
                  </div>
                  <div className="stat-sub mono">{dash.active_task ?? 'idle'}</div>
                </div>
                <div className="panel">
                  <div className="stat-label">{t.home.mcpStatus}</div>
                  <div className="stat-value">
                    <span className={`status-dot ${dash.mcp_running ? 'dot-ok' : 'dot-err'}`} />
                    {dash.mcp_running ? 'Running' : 'Stopped'}
                  </div>
                  <div className="stat-sub mono">127.0.0.1:{dash.mcp_port}/mcp</div>
                </div>
                <div className="panel">
                  <div className="stat-label">{t.home.tunnelStatus}</div>
                  <div className="stat-value">
                    <span className={`status-dot ${tunnelDot(dash.tunnel.state)}`} />
                    {dash.tunnel.state}
                  </div>
                  <div className="stat-sub mono">
                    pid={dash.tunnel.owned_pid ?? '-'} · conns={dash.tunnel.registered_connections}
                  </div>
                </div>
                <div className="panel">
                  <div className="stat-label">{t.home.publicEndpoint}</div>
                  <div className="stat-value">
                    <span className={`status-dot ${dash.public_endpoint?.reachable ? 'dot-ok' : dash.public_endpoint ? 'dot-err' : 'dot-warn'}`} />
                    {dash.public_endpoint ? (dash.public_endpoint.reachable ? 'Healthy' : dash.public_endpoint.error_kind) : 'Unchecked'}
                  </div>
                  <div className="stat-sub mono">{dash.tunnel.hostname || 'not set'}</div>
                </div>
              </div>

              <div className="grid-4">
                <div className="panel">
                  <div className="stat-label">{t.home.oauthStatus}</div>
                  <div className="stat-value" style={{ fontSize: 15 }}>
                    <span className={`status-dot ${dash.auth.mcp_verified ? 'dot-ok' : 'dot-accent'}`} />
                    {dash.auth.stage}
                  </div>
                  <div className="stat-sub">{dash.auth.stage_message ?? 'Ready'}</div>
                </div>
                <div className="panel">
                  <div className="stat-label">{t.home.clientStatus}</div>
                  <div className="stat-value" style={{ fontSize: 15 }}>
                    <span className={`status-dot ${dash.auth.status === 'paired' ? 'dot-ok' : 'dot-warn'}`} />
                    {dash.auth.status}
                  </div>
                  <div className="stat-sub mono">{dash.auth.paired_client?.client_name ?? 'none'}</div>
                </div>
                <div className="panel">
                  <div className="stat-label">{t.home.mcpSession}</div>
                  <div className="stat-value" style={{ fontSize: 15 }}>
                    {dash.auth.active_sessions_count} active
                  </div>
                  <div className="stat-sub mono">
                    last: {dash.auth.paired_client?.last_mcp_method ?? 'none'}
                  </div>
                </div>
                <div className="panel">
                  <div className="stat-label">Quick Actions</div>
                  <div className="row-inline" style={{ flexWrap: 'wrap' }}>
                    <button className="btn" onClick={() => runSafe(() => invoke('check_public_endpoint'))}>
                      {t.actions.checkConn}
                    </button>
                    <button className="btn" onClick={() => runSafe(() => invoke('reconnect_tunnel'))}>
                      {t.actions.reconnect}
                    </button>
                    <button className="btn" onClick={() => { setTab('diagnostics'); runDiag(); }}>
                      {t.nav.diagnostics}
                    </button>
                  </div>
                </div>
              </div>

              <div className="grid-2">
                <div className="panel">
                  <div className="panel-header">
                    <span className="panel-title">{t.home.chatgptConnect}</span>
                    <button className="btn" onClick={() => setTab('wizard')}>{t.nav.wizard}</button>
                  </div>
                  <div className="stat-label">{t.home.transport}</div>
                  <div className="row-inline">
                    <input
                      className="input mono"
                      readOnly
                      value={dash.tunnel.mcp_url ?? `http://127.0.0.1:${dash.mcp_port}/mcp`}
                    />
                    <button
                      className="btn"
                      onClick={() => {
                        navigator.clipboard.writeText(dash.tunnel.mcp_url ?? `http://127.0.0.1:${dash.mcp_port}/mcp`);
                        setCopied(true);
                        setTimeout(() => setCopied(false), 1800);
                      }}
                    >
                      {copied ? <Check size={14} /> : <Copy size={14} />}
                      {copied ? t.actions.copied : t.actions.copy}
                    </button>
                  </div>
                  <div className="stat-sub">
                    {dash.tunnel.mcp_url
                      ? 'Add this HTTPS URL in ChatGPT -> Settings -> Connectors -> Create (OAuth).'
                      : t.home.noTunnel}
                  </div>
                </div>

                <div className="panel">
                  <div className="panel-header">
                    <span className="panel-title">{t.home.tunnelSetup}</span>
                    <span className="stat-sub mono">
                      cloudflared: {dash.tunnel.binary_present ? (dash.tunnel.binary_version ?? 'installed') : 'missing'}
                    </span>
                  </div>
                  <div className="grid-2">
                    <div className="field">
                      <label className="field-label">Hostname (e.g. unydesk.primegate.kz)</label>
                      <input className="input mono" placeholder="unydesk.primegate.kz" value={cfHost} onChange={(e) => setCfHost(e.target.value)} />
                    </div>
                    <div className="field">
                      <label className="field-label">Tunnel ID</label>
                      <input className="input mono" placeholder="xxxxxxxx-xxxx-..." value={cfId} onChange={(e) => setCfId(e.target.value)} />
                    </div>
                  </div>
                  <div className="field">
                    <label className="field-label">Tunnel Token (DPAPI encrypted)</label>
                    <input className="input mono" type="password" placeholder="eyJhIjoi..." value={cfToken} onChange={(e) => setCfToken(e.target.value)} />
                  </div>
                  <div className="row-inline">
                    <button
                      className="btn"
                      onClick={() =>
                        runSafe(() =>
                          invoke('configure_tunnel', {
                            tunnelId: cfId,
                            hostname: cfHost,
                            token: cfToken || null,
                          })
                        )
                      }
                    >
                      {t.actions.save}
                    </button>
                    {!dash.tunnel.binary_present && (
                      <button className="btn" onClick={() => runSafe(() => invoke('download_cloudflared'))}>
                        {t.home.downloadCf}
                      </button>
                    )}
                    {dash.tunnel.state !== 'connected' && dash.tunnel.state !== 'registering' ? (
                      <button className="btn btn-primary" onClick={() => runSafe(() => invoke('start_tunnel'))}>
                        {t.home.startTunnel}
                      </button>
                    ) : (
                      <button className="btn btn-danger" onClick={() => runSafe(() => invoke('stop_tunnel'))}>
                        {t.home.stopTunnel}
                      </button>
                    )}
                  </div>
                </div>
              </div>

              <div className="panel">
                <div className="panel-header">
                  <span className="panel-title">System Telemetry</span>
                  <span className="stat-sub mono">
                    {dash.metrics.os_name} {dash.metrics.os_version} (Build {dash.metrics.build_number})
                  </span>
                </div>
                <div className="grid-4">
                  <div>
                    <div className="stat-label">CPU</div>
                    <div className="stat-value mono">{dash.metrics.cpu_usage_percent.toFixed(1)}%</div>
                    <div className="stat-sub">{dash.metrics.cpu_cores} cores</div>
                  </div>
                  <div>
                    <div className="stat-label">RAM</div>
                    <div className="stat-value mono">
                      {dash.metrics.used_memory_mb} / {dash.metrics.total_memory_mb} MB
                    </div>
                  </div>
                  <div>
                    <div className="stat-label">AI Workspace</div>
                    <div className="stat-value mono">{dash.workspace.active ? 'Active' : 'Idle'}</div>
                    <div className="stat-sub">{dash.workspace.window_count} windows</div>
                  </div>
                  <div>
                    <div className="stat-label">External Cloudflared</div>
                    <div className="stat-value mono">{dash.tunnel.external_cloudflared_services.length}</div>
                    <div className="stat-sub">Isolated child mode (no conflict)</div>
                  </div>
                </div>
              </div>
            </>
          )}

          {tab === 'wizard' && dash && (
            <div className="panel">
              <div className="panel-title">Пошаговый мастер настройки / Setup Wizard</div>
              <table className="table">
                <thead>
                  <tr><th>Шаг</th><th>Статус</th><th>Действие</th></tr>
                </thead>
                <tbody>
                  <tr>
                    <td>1. Система и локальный MCP (127.0.0.1:{dash.mcp_port})</td>
                    <td className="mono">{dash.mcp_running ? 'OK' : 'Stopped'}</td>
                    <td>
                      {!dash.mcp_running && (
                        <button className="btn btn-primary" onClick={() => runSafe(() => invoke('start_mcp_server'))}>Start MCP</button>
                      )}
                    </td>
                  </tr>
                  <tr>
                    <td>2. Наличие cloudflared.exe</td>
                    <td className="mono">{dash.tunnel.binary_present ? (dash.tunnel.binary_version ?? 'OK') : 'Missing'}</td>
                    <td>
                      {!dash.tunnel.binary_present && (
                        <button className="btn btn-primary" onClick={() => runSafe(() => invoke('download_cloudflared'))}>{t.home.downloadCf}</button>
                      )}
                    </td>
                  </tr>
                  <tr>
                    <td>3. Публичный hostname и Tunnel Token</td>
                    <td className="mono">{dash.tunnel.hostname && dash.tunnel.has_token ? dash.tunnel.hostname : 'Configure below'}</td>
                    <td>
                      <button className="btn" onClick={() => setTab('home')}>Configure on Home</button>
                    </td>
                  </tr>
                  <tr>
                    <td>4. Подключение Cloudflare Tunnel</td>
                    <td className="mono">{dash.tunnel.state} (conns={dash.tunnel.registered_connections})</td>
                    <td>
                      <button className="btn btn-primary" onClick={() => runSafe(() => invoke('start_tunnel'))}>{t.home.startTunnel}</button>
                    </td>
                  </tr>
                  <tr>
                    <td>5. Проверка DNS и HTTPS Endpoint</td>
                    <td className="mono">{dash.public_endpoint ? dash.public_endpoint.diagnosis : 'Not tested'}</td>
                    <td>
                      <button className="btn" onClick={() => runSafe(() => invoke('check_public_endpoint'))}>{t.actions.checkConn}</button>
                    </td>
                  </tr>
                  <tr>
                    <td>6. Подключение ChatGPT и OAuth-сопряжение</td>
                    <td className="mono">{dash.auth.stage}</td>
                    <td>
                      {dash.auth.pending_request && !dash.auth.pending_request.approved_redirect_url && (
                        <button className="btn btn-primary" onClick={() => runSafe(() => invoke('approve_pairing'))}>{t.actions.approve}</button>
                      )}
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          )}

          {tab === 'diagnostics' && (
            <div className="panel">
              <div className="panel-header">
                <span className="panel-title">System, Tunnel & OAuth Diagnostics</span>
                <div className="row-inline">
                  <button className="btn btn-primary" disabled={diagRunning} onClick={runDiag}>
                    <RefreshCw size={13} /> {diagRunning ? 'Checking...' : t.actions.checkAll}
                  </button>
                  {diag && (
                    <button
                      className="btn"
                      onClick={() => {
                        navigator.clipboard.writeText(diag.plain_text_report);
                        setDiagCopied(true);
                        setTimeout(() => setDiagCopied(false), 1800);
                      }}
                    >
                      {diagCopied ? <Check size={13} /> : <Copy size={13} />}
                      {diagCopied ? t.actions.copied : t.actions.copyReport}
                    </button>
                  )}
                </div>
              </div>
              {diag ? (
                <table className="table">
                  <thead>
                    <tr><th>Check</th><th>Status</th><th>Summary & Remediation</th></tr>
                  </thead>
                  <tbody>
                    {diag.items.map((it) => (
                      <tr key={it.id}>
                        <td>{it.name}</td>
                        <td className="mono">
                          <span className={`status-dot ${it.status === 'ok' ? 'dot-ok' : it.status === 'warn' ? 'dot-warn' : 'dot-err'}`} />
                          {it.status.toUpperCase()}
                        </td>
                        <td>
                          <div>{it.summary}</div>
                          {it.remediation && <div className="stat-sub">Fix: {it.remediation}</div>}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              ) : (
                <div className="stat-sub">Click "{t.actions.checkAll}" to run full diagnostics (DNS, TLS, Cloudflare, OAuth, local port, DPAPI).</div>
              )}
            </div>
          )}

          {tab === 'desktop' && (
            <div className="panel">
              <div className="panel-header">
                <span className="panel-title">Isolated AI Desktop (WinSta0\UnyDesk_AI_Workspace)</span>
                <div className="row-inline">
                  <button className="btn btn-primary" onClick={() => runSafe(async () => { await invoke('ws_start'); setWindows(await invoke('ws_list_windows')); })}>Start Workspace</button>
                  <button className="btn" onClick={() => runSafe(async () => { await invoke('ws_stop'); setWindows([]); })}>Stop Workspace</button>
                  <button className="btn" onClick={() => invoke<WindowInfo[]>('ws_list_windows').then(setWindows)}><RefreshCw size={13} /></button>
                </div>
              </div>
              <div className="row-inline">
                <input className="input mono" value={wsCmd} onChange={(e) => setWsCmd(e.target.value)} placeholder="notepad.exe" />
                <button className="btn" onClick={() => runSafe(async () => { await invoke('ws_launch_app', { commandLine: wsCmd }); setWindows(await invoke('ws_list_windows')); })}>Launch in AI Desktop</button>
              </div>
              <table className="table">
                <thead>
                  <tr><th>HWND</th><th>PID</th><th>Title</th><th>Size</th><th>Action</th></tr>
                </thead>
                <tbody>
                  {windows.map((w) => (
                    <tr key={w.hwnd}>
                      <td className="mono">{w.hwnd}</td>
                      <td className="mono">{w.pid}</td>
                      <td>{w.title}</td>
                      <td className="mono">{w.width}x{w.height}</td>
                      <td>
                        <button className="btn" onClick={() => runSafe(async () => { await invoke('ws_capture_window', { hwnd: w.hwnd, label: w.title }); setTab('vision'); })}>Capture</button>
                      </td>
                    </tr>
                  ))}
                  {windows.length === 0 && (
                    <tr><td colSpan={5} style={{ color: 'var(--text-muted)' }}>No windows in AI workspace yet.</td></tr>
                  )}
                </tbody>
              </table>
            </div>
          )}

          {tab === 'vision' && (
            <div className="panel">
              <div className="panel-header">
                <span className="panel-title">Vision & Screen Captures</span>
                <button className="btn" onClick={() => invoke<VisionCaptureRecord[]>('vision_history').then(setVisionHist)}><RefreshCw size={13} /></button>
              </div>
              {visionHist.length === 0 && <div style={{ color: 'var(--text-muted)' }}>No visual captures yet.</div>}
              <div className="grid-2">
                {visionHist.map((v) => (
                  <div key={v.id} className="panel">
                    <div className="row-inline" style={{ justifyContent: 'space-between' }}>
                      <span className="mono">{v.source}</span>
                      <span className="stat-sub mono">{v.width}x{v.height} · {(v.size_bytes / 1024).toFixed(1)} KB</span>
                    </div>
                    <img src={`data:${v.mime_type};base64,${v.preview_base64}`} style={{ width: '100%', borderRadius: 4, border: '1px solid var(--border-hairline)' }} />
                  </div>
                ))}
              </div>
            </div>
          )}

          {tab === 'browser' && browser && (
            <div className="panel">
              <div className="panel-header">
                <span className="panel-title">AI Browser (Isolated CDP)</span>
                <div className="row-inline">
                  <button className="btn btn-primary" onClick={() => runSafe(async () => setBrowser(await invoke('browser_start', { headless: true })))}>Start Headless</button>
                  <button className="btn" onClick={() => runSafe(async () => setBrowser(await invoke('browser_stop')))}>Stop</button>
                </div>
              </div>
              <div className="stat-sub">
                Detected: {browser.detected_browsers.map((b) => b.name).join(', ') || 'None'} · Active: {browser.browser_name ?? 'Stopped'} {browser.cdp_port ? `(127.0.0.1:${browser.cdp_port})` : ''}
              </div>
              <div className="row-inline">
                <input className="input mono" value={brwUrl} onChange={(e) => setBrwUrl(e.target.value)} />
                <button className="btn" onClick={() => runSafe(async () => setBrowser(await invoke('browser_open_tab', { url: brwUrl })))}>Open AI Tab</button>
              </div>
              <table className="table">
                <thead><tr><th>Tab ID</th><th>Title</th><th>URL</th><th></th></tr></thead>
                <tbody>
                  {browser.tabs.map((tb) => (
                    <tr key={tb.id}>
                      <td className="mono">{tb.id.slice(0, 12)}</td>
                      <td>{tb.title}</td>
                      <td className="mono">{tb.url}</td>
                      <td><button className="btn" onClick={() => runSafe(async () => setBrowser(await invoke('browser_close_tab', { tabId: tb.id })))}>Close</button></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          {tab === 'terminal' && (
            <div className="panel">
              <div className="panel-header">
                <span className="panel-title">CLI & PowerShell</span>
              </div>
              <div className="row-inline">
                <select className="select" style={{ width: 150 }} value={cliShell} onChange={(e) => setCliShell(e.target.value)}>
                  <option value="powershell">PowerShell</option>
                  <option value="pwsh">PowerShell 7</option>
                  <option value="cmd">CMD</option>
                </select>
                <input className="input mono" value={cliCmd} onChange={(e) => setCliCmd(e.target.value)} />
                <button
                  className="btn btn-primary"
                  onClick={() =>
                    runSafe(async () => {
                      await invoke('cli_run', { shell: cliShell, command: cliCmd, workingDir: null });
                      setCliHist(await invoke('cli_history'));
                    })
                  }
                >
                  {t.actions.run}
                </button>
              </div>
              {cliHist.map((c) => (
                <div key={c.session_id} className="panel">
                  <div className="row-inline" style={{ justifyContent: 'space-between' }}>
                    <span className="mono">{c.shell} &gt; {c.command}</span>
                    <span className="stat-sub mono">{c.status} · exit={c.exit_code ?? '-'} · {c.duration_ms}ms</span>
                  </div>
                  {(c.stdout || c.stderr) && (
                    <pre className="terminal-output">{c.stdout}{c.stderr ? `\n[stderr]\n${c.stderr}` : ''}</pre>
                  )}
                </div>
              ))}
            </div>
          )}

          {tab === 'logs' && (
            <div className="panel">
              <div className="panel-header">
                <span className="panel-title">System & MCP Logs</span>
                <div className="row-inline">
                  <select className="select" style={{ width: 130 }} value={logCat} onChange={(e) => setLogCat(e.target.value)}>
                    <option value="">All</option>
                    <option value="CORE">CORE</option>
                    <option value="MCP">MCP</option>
                    <option value="AUTH">AUTH</option>
                    <option value="CF">CF</option>
                    <option value="WS">WS</option>
                    <option value="BRW">BRW</option>
                    <option value="CLI">CLI</option>
                  </select>
                  <input className="input" style={{ width: 200 }} placeholder="Filter..." value={logFilter} onChange={(e) => setLogFilter(e.target.value)} />
                  <button className="btn" onClick={() => invoke<LogEntry[]>('get_logs', { category: logCat || null, limit: 200 }).then(setLogs)}><RefreshCw size={13} /></button>
                </div>
              </div>
              <table className="table">
                <thead><tr><th>Time</th><th>Cat</th><th>Level</th><th>Message</th></tr></thead>
                <tbody>
                  {logs
                    .filter((l) => !logFilter || l.message.toLowerCase().includes(logFilter.toLowerCase()))
                    .map((l) => (
                      <tr key={l.id}>
                        <td className="mono" style={{ whiteSpace: 'nowrap' }}>{l.timestamp.slice(11, 19)}</td>
                        <td className="mono">{l.category}</td>
                        <td className="mono">{l.level}</td>
                        <td>{l.message}</td>
                      </tr>
                    ))}
                </tbody>
              </table>
            </div>
          )}

          {tab === 'security' && dash && (
            <div className="grid-2">
              <div className="panel">
                <div className="panel-title">{lang === 'ru' ? 'Подключённые агенты' : 'Trusted agents'}</div>
                  {dash.auth.paired_clients?.map(client => (
                    <div key={client.binding_id} className="row-inline" style={{marginBottom: 6}}>
                      <span>{client.client_name}</span>
                      <button className="btn" onClick={() => runSafe(() => invoke('revoke_client', {bindingId: client.binding_id}))}>{lang === 'ru' ? 'Отключить' : 'Revoke'}</button>
                    </div>
                  ))}
                  <div className="stat-sub">{lang === 'ru' ? 'Новые агенты требуют отдельного подтверждения.' : 'Approve each new agent separately.'}</div>
                <div className="stat-sub">Stage: <span className="mono">{dash.auth.stage}</span></div>
                <div className="stat-sub">{t.security.bindingId}: <span className="mono">{dash.auth.paired_client?.binding_id ?? 'none'}</span></div>
                <div className="stat-sub">{t.security.clientName}: <span className="mono">{dash.auth.paired_client?.client_name ?? 'none'}</span></div>
                <div className="stat-sub">{t.security.activeSessions}: <span className="mono">{dash.auth.active_sessions_count}</span></div>
                <div className="row-inline" style={{ marginTop: 8 }}>
                  {dash.auth.pending_request && !dash.auth.pending_request.approved_redirect_url && (
                    <button className="btn btn-primary" onClick={() => runSafe(() => invoke('approve_pairing'))}>{t.actions.approve}</button>
                  )}
                  <button className="btn btn-danger" onClick={() => runSafe(() => invoke('reset_binding'))}>
                    <Trash2 size={14} /> {t.actions.resetBinding}
                  </button>
                </div>
              </div>

              <div className="panel">
                <div className="panel-title">Hardware & Audio Policy</div>
                <div className="stat-sub">{t.security.hardwareBan}</div>
                <div className="row-inline">
                  <span className="mono">Camera: {dash.audio.camera_access}</span>
                  <span className="mono">Mic: {dash.audio.microphone_access}</span>
                </div>
                <div className="row-inline" style={{ marginTop: 8 }}>
                  <button
                    className={`btn ${dash.audio.system_audio_enabled ? 'btn-primary' : ''}`}
                    onClick={() => runSafe(() => invoke('set_system_audio', { enabled: !dash.audio.system_audio_enabled }))}
                  >
                    {t.security.systemAudio}: {dash.audio.system_audio_enabled ? 'ON' : 'OFF'}
                  </button>
                </div>
              </div>
            </div>
          )}

          {tab === 'security' && dash && (
            <div className="panel">
              <div className="panel-title">{lang === 'ru' ? 'Очередь задач агентов' : 'Agent task queue'}</div>
              {(dash.agent_tasks ?? []).length === 0 && <div className="stat-sub">{lang === 'ru' ? 'Нет зарегистрированных задач.' : 'No registered tasks.'}</div>}
              {(dash.agent_tasks ?? []).slice().reverse().map(task => (
                <div key={task.task_id} style={{padding: '8px 0', borderBottom: '1px solid var(--border)'}}>
                  <div className="row-inline"><strong>{task.agent}: {task.title}</strong><span className="mono">{task.mode} · {task.status}</span>
                    {['running','queued'].includes(task.status) && <button className="btn" onClick={() => runSafe(() => invoke('cancel_agent_task', {taskId: task.task_id}))}>{lang === 'ru' ? 'Отменить' : 'Cancel'}</button>}
                  </div>
                  {task.summary && <div className="stat-sub">{task.summary}</div>}
                </div>
              ))}
            </div>
          )}

          {tab === 'updates' && (
            <div className="panel">
              <div className="panel-header">
                <span className="panel-title">Updates</span>
                <div className="row-inline">
                  <button className="btn btn-primary" onClick={() => runSafe(async () => { await invoke('check_updates'); setUpdStatus(await invoke('update_status')); })}>{t.actions.checkUpdates}</button>
                  {updStatus?.has_backup && (
                    <button className="btn" onClick={() => runSafe(() => invoke('rollback_update'))}>{t.actions.rollback}</button>
                  )}
                </div>
              </div>
              <div className="mono">Current: v{updStatus?.current_version ?? dash?.version ?? '2.0.0'}</div>
              <div className="stat-sub">
                {updStatus?.available_version
                  ? `Available: v${updStatus.available_version.version}`
                  : (lang === 'ru' ? 'Нет подтверждённого нового релиза.' : 'No verified newer release found.')}
              </div>
              {updStatus?.downloaded_path && <div className="stat-sub">{lang === 'ru' ? 'Обновление скачано и проверено. Установите его после завершения работы: ' : 'Update downloaded and verified. Install after finishing work: '}{updStatus.downloaded_path}</div>}
              {cfg && <label className="check-row"><input type="checkbox" checked={cfg.auto_check_updates} onChange={(e) => runSafe(async () => { const next = { ...cfg, auto_check_updates: e.target.checked }; setCfg(await invoke<AppConfig>('save_config', { config: next })); })} /> {lang === 'ru' ? 'Скачивать обновления при запуске' : 'Download updates on startup'}</label>}
            </div>
          )}

          {tab === 'settings' && cfg && (
            <div className="panel">
              <div className="panel-title">Settings & Autostart</div>
              <div className="grid-2">
                <div className="field">
                  <label className="field-label">Language</label>
                  <select className="select" value={cfg.language} onChange={(e) => setCfg({ ...cfg, language: e.target.value as 'ru' | 'en' })}>
                    <option value="ru">Русский</option>
                    <option value="en">English</option>
                  </select>
                </div>
                <div className="field">
                  <label className="field-label">Theme</label>
                  <select className="select" value={cfg.theme} onChange={(e) => setCfg({ ...cfg, theme: e.target.value as 'dark' | 'light' })}>
                    <option value="dark">Dark</option>
                    <option value="light">Light</option>
                  </select>
                </div>
                <div className="field">
                  <label className="field-label">Image Quality (30-95)</label>
                  <input className="input mono" type="number" value={cfg.image_quality} onChange={(e) => setCfg({ ...cfg, image_quality: Number(e.target.value) })} />
                </div>
                <div className="field">
                  <label className="field-label">Command Timeout (sec)</label>
                  <input className="input mono" type="number" value={cfg.command_timeout_secs} onChange={(e) => setCfg({ ...cfg, command_timeout_secs: Number(e.target.value) })} />
                </div>
              </div>
              <div className="row-inline" style={{ flexWrap: 'wrap', gap: 16, marginTop: 8 }}>
                <label className="row-inline">
                  <input type="checkbox" checked={cfg.autostart} onChange={(e) => setCfg({ ...cfg, autostart: e.target.checked })} />
                  <span>Start UnyDesk with Windows</span>
                </label>
                <label className="row-inline">
                  <input type="checkbox" checked={cfg.auto_start_mcp} onChange={(e) => setCfg({ ...cfg, auto_start_mcp: e.target.checked })} />
                  <span>Auto-start MCP Server</span>
                </label>
                <label className="row-inline">
                  <input type="checkbox" checked={cfg.auto_start_tunnel} onChange={(e) => setCfg({ ...cfg, auto_start_tunnel: e.target.checked })} />
                  <span>Auto-start Cloudflare Tunnel</span>
                </label>
                <label className="row-inline">
                  <input type="checkbox" checked={cfg.minimize_to_tray} onChange={(e) => setCfg({ ...cfg, minimize_to_tray: e.target.checked })} />
                  <span>Minimize to system tray on close</span>
                </label>
              </div>
              <div className="row-inline" style={{ marginTop: 8 }}>
                <div className="field" style={{ width: 180 }}>
                  <label className="field-label">Local MCP Port (must match Cloudflare route)</label>
                  <input className="input mono" value={portInput} onChange={(e) => setPortInput(e.target.value)} />
                </div>
                <button className="btn" style={{ marginTop: 20 }} onClick={() => runSafe(() => invoke('set_mcp_port', { port: Number(portInput) }))}>
                  Apply Port
                </button>
              </div>
              <div>
                <button className="btn btn-primary" onClick={() => runSafe(async () => setCfg(await invoke('save_config', { config: cfg })))}>
                  {t.actions.save}
                </button>
              </div>
            </div>
          )}
        </main>
      </div>
    </div>
  );
}

export interface PublicEndpointCheck {
  reachable: boolean;
  status_code: number | null;
  diagnosis: string;
  error_kind: string;
}

export interface DiagnosticItem {
  id: string;
  name: string;
  status: 'ok' | 'warn' | 'error';
  summary: string;
  remediation: string | null;
}

export interface DiagnosticsReport {
  generated_at: string;
  version: string;
  overall_ok: boolean;
  items: DiagnosticItem[];
  plain_text_report: string;
}

export interface DashboardState {
  version: string;
  is_portable: boolean;
  agent_state: 'running' | 'paused' | 'stopped';
  active_task: string | null;
  agent_tasks?: { task_id: string; agent: string; title: string; mode: string; status: string; summary: string; created_at: string; finished_at: string | null }[];
  mcp_running: boolean;
  mcp_port: number;
  tunnel: {
    state: 'stopped' | 'downloading' | 'starting' | 'registering' | 'connected' | 'reconnecting' | 'error';
    binary_present: boolean;
    binary_path: string | null;
    binary_version: string | null;
    has_token: boolean;
    hostname: string;
    tunnel_id: string;
    mcp_url: string | null;
    last_error: string | null;
    owned_pid: number | null;
    registered_connections: number;
    external_cloudflared_services: string[];
  };
  public_endpoint: PublicEndpointCheck | null;
  auth: {
    status: 'unpaired' | 'pending_approval' | 'awaiting_token_exchange' | 'paired';
    stage: string;
    stage_message: string | null;
    paired_clients?: { binding_id: string; client_id: string; client_name: string; paired_at: string; last_seen_at: string | null; last_mcp_method: string | null }[];
    paired_client: {
      binding_id: string;
      client_id: string;
      client_name: string;
      paired_at: string;
      last_seen_at: string | null;
      last_mcp_method: string | null;
    } | null;
    pending_request: {
      request_id: string;
      client_id: string;
      client_name: string;
      requested_at: string;
      approved_redirect_url: string | null;
    } | null;
    active_sessions_count: number;
    mcp_verified: boolean;
  };
  workspace: {
    active: boolean;
    desktop_name: string;
    window_count: number;
    launched_pids: number[];
  };
  audio: {
    system_audio_enabled: boolean;
    loopback_capturing: boolean;
    camera_access: string;
    microphone_access: string;
    whisper_available: boolean;
  };
  metrics: {
    os_name: string;
    os_version: string;
    build_number: number;
    is_windows_11: boolean;
    cpu_brand: string;
    cpu_cores: number;
    cpu_usage_percent: number;
    total_memory_mb: number;
    used_memory_mb: number;
  };
}

export interface WindowInfo {
  hwnd: number;
  pid: number;
  title: string;
  visible: boolean;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface VisionCaptureRecord {
  id: string;
  timestamp: string;
  source: string;
  width: number;
  height: number;
  mime_type: string;
  size_bytes: number;
  preview_base64: string;
}

export interface BrowserTab {
  id: string;
  title: string;
  url: string;
}

export interface BrowserStatus {
  running: boolean;
  browser_name: string | null;
  cdp_port: number | null;
  tabs: BrowserTab[];
  detected_browsers: { id: string; name: string; executable: string; supports_cdp: boolean }[];
}

export interface CliSessionRecord {
  session_id: string;
  shell: string;
  command: string;
  working_dir: string;
  status: string;
  exit_code: number | null;
  stdout: string;
  stderr: string;
  duration_ms: number;
}

export interface LogEntry {
  id: number;
  timestamp: string;
  level: string;
  category: string;
  message: string;
  details: string | null;
}

export interface AppConfig {
  config_version?: number;
  language: 'ru' | 'en';
  theme: 'dark' | 'light';
  autostart: boolean;
  auto_start_mcp: boolean;
  auto_start_tunnel: boolean;
  minimize_to_tray: boolean;
  workspace_dirs: string[];
  capture_fps: number;
  image_quality: number;
  command_timeout_secs: number;
  log_level: string;
  max_log_entries: number;
  system_audio_capture_enabled: boolean;
  main_space_mode_allowed: boolean;
  tunnel: {
    enabled: boolean;
    tunnel_id: string;
    hostname: string;
    local_mcp_port: number;
  };
  update_channel: string;
  auto_check_updates: boolean;
}

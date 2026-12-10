## v2.2

- Run dashboard sampling outside the UI thread and avoid overlapping refreshes.
- Cache tunnel executable and service probes for 60 seconds with a bounded background worker.
- Cache system telemetry for five seconds and avoid enumerating all processes on startup.
- Defer startup update checks so the main window can become responsive first.

## v2.1

- Route background clicks to visible child controls and map coordinates correctly.
- Route text to an explicit child HWND or a confirmed focused child.
- Add a verified optional FFmpeg/Whisper installer.
- Test all 50 MCP tools on Windows using synthetic fixtures.

## v2 — 2026-12-09

- Multiple independently approved MCP clients with individual revocation.
- Shared agent task queue, concurrent read tasks, exclusive write tasks, ownership checks and Windows completion notifications.
- Fixed legacy config backup and added multi-agent integration tests.
- Automatic release publishing from the main branch when version changes.

## v1.2 — 2026-12-09

- Fixed CLI output capture and added asynchronous command sessions.
- Added file and empty-directory creation/deletion, UTF-16 and UTF-8 BOM support, and safe line ranges.
- Fixed child-window targeting and report queued GUI messages instead of claiming delivery.
- Added local FFmpeg/FFprobe discovery and unique transcription staging paths.
- Check official GitHub releases at startup and download packages with verified SHA-256. Installation remains manual.
- Added Windows build smoke tests, release packaging checks and a release workflow.

# Changelog

## [1.1.0] - 2026-12-08
### Fixed & Improved
- **OAuth 2.1 + PKCE Pairing**: Fixed incomplete pairing where browser remained waiting after approval; added `/oauth/authorize/status` polling and automatic redirect back to ChatGPT `redirect_uri` with `code` and `state`.
- **OAuth Discovery & Token Endpoint**: Added `/.well-known/oauth-protected-resource/mcp`, external HTTPS metadata URLs, JSON/Form/Basic Auth support on `/oauth/token`, `grant_type=refresh_token`, `Mcp-Session-Id`, `DELETE /mcp`, and DPAPI persistence of active sessions across restarts/reboots.
- **Cloudflare Tunnel**: Runs strictly as an owned child process (`cloudflared tunnel --no-autoupdate run`) with `TUNNEL_TOKEN` env, avoiding conflicts with existing system Cloudflared services. Added `stderr` registration tracking (`Registering` -> `Connected`), exponential backoff auto-reconnect, hostname normalization/validation (blocks `.mcp`/`.local`), and HTTP 530 (1033) / 502 / DNS / TLS diagnosis.
- **Autostart & Migration**: Added Windows `HKCU\...\Run` autostart sync, `auto_start_mcp` / `auto_start_tunnel` options, and automatic `config.json` v1.0.0 -> v2 migration with `.v1.bak` backup.
- **UI**: Added Setup Wizard (`Мастер настройки`), Diagnostics (`Диагностика` with `Проверить всё` and secret-free report export), and per-component live statuses on Home.

## [1.0.0] - 2026-12-07
### Added
- Rust core (`unydesk-core`) with Windows DPAPI secret storage, Job Object child lifecycle (`KILL_ON_JOB_CLOSE`), telemetry, and structured `UNY-*` error system (`ERROR_CODES.txt`).
- OAuth 2.1 + PKCE + Dynamic Client Registration (`unydesk-auth`) with single trusted client enforcement and UI-only binding reset.
- Streamable HTTP (`/mcp`) and STDIO MCP server (`unydesk-mcp`) covering System, Filesystem, CLI, Workspace, UIA, Browser, Vision, and Audio tools.
- Isolated Windows Desktop workspace (`unydesk-workspace`) with `PrintWindow` capture, targeted `PostMessageW`, and Windows UI Automation (`IUIAutomation`).
- Chromium CDP isolated browser controller (`unydesk-browser`) + MV3 Tab Bridge extension (`browser-extension/`).
- Async PowerShell/pwsh/cmd CLI runner (`unydesk-cli`) with `CREATE_NO_WINDOW`, streaming output, timeouts, and cancellation.
- Vision & media module (`unydesk-vision`) with image optimization, Windows OCR (`Windows.Media.Ocr`), and `ffmpeg`/`ffprobe` video frame extraction.
- Audio module (`unydesk-audio`) with opt-in WASAPI Loopback capture, `ffmpeg` + `whisper.cpp` transcription, and architectural camera/mic ban.
- Official `cloudflared` downloader with SHA-256 verification and managed persistent tunnel (`unydesk-tunnel`).
- SemVer GitHub Releases updater (`unydesk-updater`) with resumable downloads, SHA-256 + Ed25519 verification, backup, and rollback.
- Tauri v2 + React/TypeScript desktop UI with RU/EN localization, Dark/Light themes, and System Tray integration.
- Inno Setup 6 installer (`UnyDesk-Setup-x64.exe`) and Portable distribution (`UnyDesk-Portable-x64.zip`).

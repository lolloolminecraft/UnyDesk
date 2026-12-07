# Changelog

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

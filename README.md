# UnyDesk

**UnyDesk** is a local Windows computer-control & Model Context Protocol (MCP) bridge that lets ChatGPT and compatible AI agents work with Windows, programs, browsers, files, terminals, and GUIs **without interfering with the user**.

## Core Principles
- **Zero User Interference**: AI operates in an isolated Windows Desktop (`WinSta0\UnyDesk_AI_Workspace`), isolated CDP browser tabs, and `CREATE_NO_WINDOW` CLI sessions. Physical mouse, keyboard, and active window focus are never hijacked.
- **Single Trusted Client Security**: OAuth 2.1 + PKCE + Dynamic Client Registration with single-client pairing, DPAPI-encrypted secrets, and UI-only revocation (`Delete binding and create new`).
- **Hardware Privacy**: Camera and microphone access are permanently blocked at the architectural level (`UNY-AUD-0004`). System audio loopback (WASAPI) is strictly opt-in.
- **Persistent Cloudflare Tunnel**: Managed `cloudflared` named tunnel with SHA-256 binary verification and DPAPI token storage.

## Quick Start (ChatGPT Connection)
1. Launch **UnyDesk** (Installed or Portable).
2. In **Home**, enter your Cloudflare Tunnel **Hostname**, **Tunnel ID**, and **Tunnel Token**, then click **Save** -> **Download cloudflared** -> **Start tunnel**.
3. Copy the HTTPS MCP URL (`https://<your-hostname>/mcp`).
4. In ChatGPT, create a new MCP Connector with that URL (OAuth).
5. When ChatGPT connects, click **Approve pairing** in UnyDesk.

## Documentation
- [Build & Packaging](BUILD.md)
- [Error Codes](ERROR_CODES.txt)
- [Security Policy](SECURITY.md)
- [Update Signing](docs/UPDATES_SIGNING.md)

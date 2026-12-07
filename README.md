<div align="center">

<img src="assets/logo.svg" alt="UnyDesk logo" width="96" height="96" />

<h1>UnyDesk</h1>

<p><strong>Your PC. Your AI. Your control.</strong></p>

<p>Background-first Windows automation for AI agents, powered by the Model Context Protocol.</p>

[![Release](https://img.shields.io/github/v/release/lolloolminecraft/UnyDesk?include_prereleases&style=flat-square&color=2563eb)](https://github.com/lolloolminecraft/UnyDesk/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-2563eb?style=flat-square)](LICENSE)
[![Windows](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078D4?style=flat-square)](#requirements)
[![Rust](https://img.shields.io/badge/Rust-Core-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white)](https://tauri.app/)
[![Stars](https://img.shields.io/github/stars/lolloolminecraft/UnyDesk?style=flat-square&color=EAB308)](https://github.com/lolloolminecraft/UnyDesk/stargazers)

<br />

<a href="https://github.com/lolloolminecraft/UnyDesk/releases/download/v1.0.0/UnyDesk-Portable-x64.zip"><img alt="Download Portable" src="https://img.shields.io/badge/Download-Portable%20x64-2563EB?style=for-the-badge&logo=windows&logoColor=white" /></a>
<a href="https://github.com/lolloolminecraft/UnyDesk/releases"><img alt="All releases" src="https://img.shields.io/badge/All-Releases-30363D?style=for-the-badge&logo=github" /></a>

[English](README.md) · [Русский](README_RU.md) · [Report a bug](https://github.com/lolloolminecraft/UnyDesk/issues/new/choose)

</div>

---

## Why UnyDesk?

Most desktop automation tools interact with the same cursor and active window as the user. UnyDesk takes a different approach: an AI agent should have its own workspace, while you keep working on yours.

UnyDesk is a free, open-source MCP bridge that connects compatible AI clients to your Windows PC. Its Rust core provides desktop, browser, terminal, filesystem and media tools through a local application and an authenticated remote connection.

> [!NOTE]
> **v1.0.0 is an early public pre-release.** Background isolation, compatibility and security behavior need real-world validation. UnyDesk itself has no paid command quota; external services may have their own requirements and limits.

## Features

| Capability | What UnyDesk provides |
| :--- | :--- |
| **Background workspace** | Separate Win32 desktop, targeted window automation and workspace preview. |
| **Browser automation** | Chromium CDP integration and a Manifest V3 tab bridge. |
| **Terminal & files** | PowerShell, CMD, command output, cancellation and filesystem tools. |
| **Vision** | Window screenshots, image processing, Windows OCR and video frame extraction. |
| **Audio** | Opt-in WASAPI system-audio capture and local transcription integration. |
| **MCP connectivity** | Streamable HTTP and STDIO server, OAuth 2.1 / PKCE and trusted-client pairing. |
| **Persistent tunnel** | Named Cloudflare Tunnel management and protected credential storage. |
| **Desktop UI** | Tauri 2 + React, Russian / English, light / dark themes, logs and status. |
| **Updates** | GitHub Releases update mechanism, backup and rollback support under development. |

## How it works

```mermaid
flowchart TD
    A["ChatGPT / compatible MCP client"] --> B["Authenticated HTTPS / MCP"]
    B --> C["Cloudflare named tunnel"]
    C --> D["UnyDesk · Rust core"]
    D --> E["AI workspace"]
    D --> F["Browser / CDP"]
    D --> G["CLI and files"]
    D --> H["Vision and audio"]
    U["User's desktop"] -. "Local approval and stop controls" .-> D
```

The background-first design avoids using the user's physical pointer or active window wherever supported. Not every Windows application supports independent background interaction.

## Download

| Edition | Availability |
| :--- | :--- |
| Portable · Windows x64 | [Download v1.0.0 ZIP](https://github.com/lolloolminecraft/UnyDesk/releases/download/v1.0.0/UnyDesk-Portable-x64.zip) |
| Installer · Windows x64 | Installer build scripts are included; no installer asset is currently attached to v1.0.0. |
| Source code | [Browse repository](https://github.com/lolloolminecraft/UnyDesk/tree/main) |
| Error reference | [ERROR_CODES.txt](ERROR_CODES.txt) |

### Requirements

- Windows 10 or Windows 11, 64-bit.
- WebView2 Runtime for the desktop UI.
- A configured named Cloudflare Tunnel and hostname for remote connections.
- An MCP-compatible client supporting the required authentication method.
- Optional media dependencies for OCR, video or local transcription features as applicable.

## Quick start

1. Download the portable ZIP, extract it to a folder and run `UnyDesk.exe`.
2. Open **Home** and enter your Cloudflare Tunnel hostname, ID and token.
3. Click **Save**, download `cloudflared` if necessary, and start the tunnel.
4. Copy the HTTPS MCP endpoint, e.g. `https://your-hostname.example/mcp`.
5. Configure an MCP-compatible client using OAuth and approve pairing locally in UnyDesk.

ChatGPT custom MCP availability depends on the client, plan and permissions. Never publish tunnel tokens or pairing credentials.

## Security & privacy

UnyDesk is designed around local approval, one trusted-client binding, DPAPI secret storage and opt-in system audio. Camera and microphone capture are not exposed as dedicated tools. Broad shell access is **not** a hardware privacy sandbox, and a separate Windows desktop is **not** a full security boundary.

> [!WARNING]
> Only connect trusted clients. Do not expose an unauthenticated command endpoint. Use manual, reviewed updates until production update signing and verification have been validated.

Read the [security policy](SECURITY.md) and [update signing guidance](docs/UPDATES_SIGNING.md).

## Build from source

Install Rust (MSVC toolchain), Visual Studio C++ Build Tools, Node.js and Inno Setup 6. From the repository root:

```powershell
npm ci
npm run build
cargo test --workspace
cargo build --release -p unydesk
.\scripts\package-release.ps1
```

The packaging script targets `dist-release/` for Installer and Portable artifacts. See [BUILD.md](BUILD.md) for details.

## Project structure

| Path | Responsibility |
| :--- | :--- |
| `crates/` | Rust workspace: core, auth, MCP, browser, CLI, vision, audio, tunnel, updater and workspace. |
| `src-tauri/` | Desktop application and Tauri commands. |
| `src/` | React / TypeScript interface and localization. |
| `browser-extension/` | Chromium browser bridge. |
| `installer/`, `scripts/` | Installer and release packaging. |
| `docs/` | Additional technical documentation. |

## Documentation

[Build & packaging](BUILD.md) · [Changelog](CHANGELOG.md) · [Error codes](ERROR_CODES.txt) · [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md) · [Third-party licenses](THIRD_PARTY_LICENSES.txt)

## Make it yours

UnyDesk is built for the open-source community. Fork it, experiment, create your own build, or send a pull request. The original source is available under the [MIT License](LICENSE); third-party components retain their respective licenses.

<div align="center">

**AI should help you work — not get in your way.**

[Star the project](https://github.com/lolloolminecraft/UnyDesk) · [Fork UnyDesk](https://github.com/lolloolminecraft/UnyDesk/fork) · [Join the development](https://github.com/lolloolminecraft/UnyDesk/issues)

</div>

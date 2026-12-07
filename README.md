# UnyDesk

**Your PC. Your AI. Your control.**

Free, open-source Windows automation and Model Context Protocol (MCP) bridge for AI agents, designed to work in the background without interrupting the user.

[Downloads and releases](https://github.com/lolloolminecraft/UnyDesk/releases) · [Report an issue](https://github.com/lolloolminecraft/UnyDesk/issues) · [Русский](README_RU.md)

## Features

- Rust core with a Tauri v2 / React desktop interface.
- Background Windows desktop, targeted window automation and Chromium CDP integration.
- Filesystem, PowerShell and CLI tools, screenshots, OCR and media analysis.
- Named Cloudflare Tunnel and OAuth 2.1 / PKCE client pairing.
- Opt-in system audio transcription; no dedicated camera or microphone capture tools.
- Installer and portable Windows x64 distributions.

## Getting started

1. Download the installer or portable ZIP from Releases when available.
2. Start UnyDesk and configure your named Cloudflare Tunnel (hostname, ID and token).
3. Copy the HTTPS MCP endpoint and configure a compatible MCP client with OAuth.
4. Approve the pairing locally.

## Project status

Version 1.0.0 is an early release. Compatibility, background isolation, browser integration and update security require real-world validation. UnyDesk exposes powerful computer-control tools: only pair trusted clients and never expose an unauthenticated endpoint. CLI access is not a hardware privacy sandbox. No paid usage quotas are imposed by UnyDesk; external services may have their own limits.

## Development

See [BUILD.md](BUILD.md), [SECURITY.md](SECURITY.md), [CHANGELOG.md](CHANGELOG.md), and [ERROR_CODES.txt](ERROR_CODES.txt) once source files are published.

## Contributing

Fork the repository, modify the source, build your own version and submit pull requests. Bug reports and feature requests are welcome.

## License

MIT. Free for personal and commercial use, modification and redistribution, subject to retaining the license and copyright notices. Third-party components retain their own licenses.

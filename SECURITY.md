# Security Policy

## Threat Model & Core Guarantees
- **Single Trusted Client**: Only one OAuth 2.1 + PKCE client may pair with UnyDesk at a time. A second client cannot overwrite an active binding.
- **UI-Only Revocation**: Deleting a binding and revoking all tokens is only possible from the local UnyDesk desktop UI (`Delete binding and create new`). MCP tools cannot reset pairing or alter update channels/signing keys.
- **No Unauthenticated Execution**: UnyDesk never exposes an unauthenticated arbitrary command execution endpoint.
- **DPAPI Secret Storage**: Cloudflare Tunnel tokens, signing keys, and pairing records are encrypted at rest using Windows DPAPI (`CryptProtectData`) and redacted from logs.
- **Hardware Privacy**: Physical cameras and microphones are permanently blocked at the architectural and tool-schema level (`UNY-AUD-0004`). System audio loopback is strictly opt-in by the user.
- **User Space Isolation**: Background AI operations run on an isolated Windows Desktop (`WinSta0\UnyDesk_AI_Workspace`), headless/isolated CDP browser, or `CREATE_NO_WINDOW` CLI sessions without stealing focus or moving the physical mouse/keyboard.

## Reporting a Vulnerability
Please report security vulnerabilities privately via GitHub Security Advisories or email the maintainers before public disclosure. Do not include tokens, pairing IDs, or local logs in public issues.

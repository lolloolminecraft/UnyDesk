# Security Policy

UnyDesk is a remote computer-control application. Only connect trusted MCP clients. Never expose an unauthenticated command execution endpoint.

The design includes OAuth 2.1 / PKCE, single-client pairing, local revocation, DPAPI secret storage and background-first Windows automation. These mechanisms are not an independent security audit or a guarantee of complete isolation. Unrestricted shell access can bypass application-level camera and microphone restrictions; hardware privacy requires separate enforcement. Update signatures and the release channel must be validated before relying on automatic updates.

Report vulnerabilities privately through GitHub's private vulnerability reporting feature if enabled, or request a private contact channel from the maintainer. Do not publish credentials, pairing IDs or sensitive local logs.

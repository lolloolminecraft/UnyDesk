# Multi-agent operation (v2)

Connect each agent to the same running UnyDesk Streamable HTTP MCP endpoint. A new OAuth client requires explicit local approval. Existing trusted clients remain valid when another client is added. The Security page lists trusted clients and supports individual revocation. Do not share a bearer token between independent clients.

For multi-step work:

1. Call task_begin with a short title and mode (read or write).
2. If the returned status is queued, use task_status until it is running. Do not perform the work while queued.
3. Pass the task_id with every tool call belonging to the task.
4. Wait for any cli_start command to finish (cli_status) or cancel it (cli_cancel).
5. Call task_finish with completed, failed or cancelled and a concise summary. The local desktop receives a Windows notification if permitted by the operating system, and the task history is visible on the Security page.

Read tasks can run concurrently. Write tasks reserve shared computer resources and run one at a time. GUI, browser, filesystem writes and arbitrary CLI commands are treated conservatively as write operations. A task cannot be used by a different authenticated client. A read task cannot invoke a write tool. Legacy individual calls remain supported when no task reserves the computer. A legacy multi-step sequence is not protected across calls: clients should explicitly register their task.

The coordinator is shared only within one running server process; launching separate STDIO servers or another application instance does not share its queue. It is not an OS sandbox. Agents with full computer-control permissions remain trusted. Tasks are held in memory, and a server restart interrupts them. The local user can cancel queued or idle tasks. A task with a running CLI command must stop that command before it can be finished.

The updater checks the official GitHub Releases endpoint and downloads the correct installer/portable asset after verifying its SHA-256 digest. Downloaded updates are not executed silently; install them after finishing active work. Keep existing authorization data when upgrading.

Releases: internal versions use X.Y.0, public tags use vX for major versions and vX.Y for minor versions. The main-branch workflow builds, runs integration and smoke tests, and publishes a new tag with both distribution formats and SHA256SUMS.txt. Existing releases are never overwritten.

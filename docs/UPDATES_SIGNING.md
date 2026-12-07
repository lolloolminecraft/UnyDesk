# UnyDesk Update Signing Guide

UnyDesk verifies every downloaded update against both SHA-256 and an Ed25519 signature before staging or replacing binaries.

## Key Management
- **Private signing keys must never be committed to source control.**
- `crates/unydesk-updater/src/lib.rs` embeds only the **public** Ed25519 verifying key (`EMBEDDED_PUBLIC_KEY_B64`).
- For production releases:
  1. Generate an Ed25519 keypair offline (e.g. via OpenSSL `openssl genpkey -algorithm ed25519 -out release.key`).
  2. Export the SPKI public key in base64 and set `EMBEDDED_PUBLIC_KEY_B64`.
  3. Store the private key in GitHub Actions Secrets (`UNYDESK_SIGNING_KEY`).
  4. Sign the SHA-256 hex digest of each release artifact and publish `SHA256: <hex>` and `SIG: <base64>` in the GitHub Release body.

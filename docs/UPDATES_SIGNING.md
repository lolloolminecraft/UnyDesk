# UnyDesk update signing

The 1.0.0 source originally allowed missing checksums and signatures. Do not rely on automatic installation in that build. The hardened source requires a SHA-256 checksum, Ed25519 signature and a configured trusted public key.

The public key is provided at build time through UNYDESK_UPDATE_PUBLIC_KEY_B64. Never publish or embed the private key. Build binaries with the verified public key before enabling signed distribution.

Sign the lowercase hexadecimal SHA-256 digest of each exact final artifact using the private Ed25519 key. Include the following separate metadata lines in the release body:

```
SHA256-UnyDesk-Setup-x64.exe: <64 hexadecimal characters>
SIG-UnyDesk-Setup-x64.exe: <base64 signature>
SHA256-UnyDesk-Portable-x64.zip: <64 hexadecimal characters>
SIG-UnyDesk-Portable-x64.zip: <base64 signature>
```

A SHA256SUMS.txt file alone is not an authenticated release manifest. Until a production key is configured and validation is tested, use manual installation of reviewed releases.

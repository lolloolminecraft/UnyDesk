# Building UnyDesk

## Prerequisites (Windows 10 / 11 x64)
- Rust (`stable-x86_64-pc-windows-msvc`, configured automatically via `rust-toolchain.toml`)
- Visual Studio 2022 Build Tools (Desktop development with C++)
- Node.js 20+ and npm
- Inno Setup 6 (`ISCC.exe`) for building `UnyDesk-Setup-x64.exe`

## Development
```powershell
npm install
npm run build
cargo test --workspace
cargo run -p unydesk
```

## Release Packaging
```powershell
npm run build
cargo build --release -p unydesk
.\scripts\package-release.ps1
```
Outputs are placed in `dist-release/`:
- `UnyDesk-Setup-x64.exe`
- `UnyDesk-Portable-x64.zip`

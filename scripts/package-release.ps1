param(
    [string]$Configuration = "release"
)
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$OutDir = Join-Path $Root "dist-release"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$ExePath = Join-Path $Root "target\$Configuration\unydesk.exe"
if (-not (Test-Path $ExePath)) {
    throw "Built binary not found at $ExePath. Run 'cargo build --release -p unydesk' first."
}

# 1. Build Portable ZIP
$PortableStaging = Join-Path $OutDir "portable-staging"
Remove-Item -Recurse -Force $PortableStaging -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $PortableStaging | Out-Null

Copy-Item $ExePath (Join-Path $PortableStaging "UnyDesk.exe")
New-Item -ItemType File -Force -Path (Join-Path $PortableStaging "portable.flag") | Out-Null
Copy-Item (Join-Path $Root "ERROR_CODES.txt") $PortableStaging
Copy-Item (Join-Path $Root "LICENSE") $PortableStaging
Copy-Item (Join-Path $Root "THIRD_PARTY_LICENSES.txt") $PortableStaging
Copy-Item -Recurse (Join-Path $Root "browser-extension") (Join-Path $PortableStaging "browser-extension")

$PortableZip = Join-Path $OutDir "UnyDesk-Portable-x64.zip"
Remove-Item $PortableZip -Force -ErrorAction SilentlyContinue
Compress-Archive -Path "$PortableStaging\*" -DestinationPath $PortableZip -CompressionLevel Optimal
Remove-Item -Recurse -Force $PortableStaging
Write-Output "Created $PortableZip"

# 2. Build Inno Setup Installer
$Iscc = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source
if (-not $Iscc) {
    $Iscc = "C:\Users\User\AppData\Local\Programs\Inno Setup 6\ISCC.exe"
}
if (-not (Test-Path $Iscc)) {
    throw "Inno Setup compiler ISCC.exe not found."
}
& $Iscc (Join-Path $Root "installer\unydesk.iss")
Write-Output "Created $(Join-Path $OutDir 'UnyDesk-Setup-x64.exe')"

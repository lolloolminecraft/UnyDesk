param([string]$Configuration = "release")
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$OutDir = Join-Path $Root "dist-release"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$ExePath = Join-Path $Root "target\$Configuration\unydesk.exe"
if (-not (Test-Path $ExePath)) { throw "Built binary not found: $ExePath" }
$PortableStaging = Join-Path $OutDir "portable-staging"
Remove-Item -Recurse -Force $PortableStaging -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $PortableStaging | Out-Null
Copy-Item $ExePath (Join-Path $PortableStaging "UnyDesk.exe")
New-Item -ItemType File -Force -Path (Join-Path $PortableStaging "portable.flag") | Out-Null
foreach ($name in @("ERROR_CODES.txt","LICENSE","THIRD_PARTY_LICENSES.txt")) { Copy-Item (Join-Path $Root $name) $PortableStaging }
Copy-Item -Recurse (Join-Path $Root "browser-extension") (Join-Path $PortableStaging "browser-extension")
Copy-Item (Join-Path $Root "scripts\Install-MediaTools.ps1") $PortableStaging
Copy-Item (Join-Path $Root "scripts\Install-MediaTools.cmd") $PortableStaging
$PortableZip = Join-Path $OutDir "UnyDesk-Portable-x64.zip"
Remove-Item $PortableZip -Force -ErrorAction SilentlyContinue
Compress-Archive -Path "$PortableStaging\*" -DestinationPath $PortableZip -CompressionLevel Optimal
Remove-Item -Recurse -Force $PortableStaging
$Iscc = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source
if (-not $Iscc) {
    $Iscc = @(
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 7\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 7\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 7\ISCC.exe"
    ) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if (-not $Iscc) { throw "Inno Setup compiler ISCC.exe not found" }
$Setup = Join-Path $OutDir "UnyDesk-Setup-x64.exe"
Remove-Item $Setup -Force -ErrorAction SilentlyContinue
& $Iscc (Join-Path $Root "installer\unydesk.iss")
if ($LASTEXITCODE -ne 0 -or -not (Test-Path $Setup)) { throw "Inno Setup compilation failed" }
@($Setup,$PortableZip) | ForEach-Object {
    $h = (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash.ToLowerInvariant()
    "$h  $([IO.Path]::GetFileName($_))"
} | Set-Content -Encoding ASCII (Join-Path $OutDir "SHA256SUMS.txt")
Write-Output "Release packages created: $OutDir"

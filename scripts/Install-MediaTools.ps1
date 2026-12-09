param([string]$BinDir, [string]$CacheDir)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
if (-not $BinDir) {
    if ((Test-Path (Join-Path $PSScriptRoot "portable.flag")) -or (Test-Path (Join-Path $PSScriptRoot "unydesk.portable"))) {
        $BinDir = Join-Path $PSScriptRoot "data\bin"
    } else {
        $BinDir = Join-Path $env:LOCALAPPDATA "UnyDesk\bin"
    }
}
$OwnCache = -not $CacheDir
if ($OwnCache) { $CacheDir = Join-Path $env:TEMP ("unydesk-media-" + [guid]::NewGuid()) }
New-Item -ItemType Directory -Force -Path $BinDir,$CacheDir | Out-Null
function Fetch-Verified([string]$Url,[string]$Name,[string]$Sha) {
    $p = Join-Path $CacheDir $Name
    if (-not (Test-Path -LiteralPath $p) -or (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLowerInvariant() -ne $Sha) {
        Write-Host "Downloading $Name"
        $tmp = "$p.part"
        Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $tmp
        if ((Get-FileHash -LiteralPath $tmp -Algorithm SHA256).Hash.ToLowerInvariant() -ne $Sha) {
            Remove-Item -LiteralPath $tmp -Force
            throw "SHA256 mismatch: $Name"
        }
        Move-Item -LiteralPath $tmp -Destination $p -Force
    }
    return $p
}
function Copy-Verified([string]$Source,[string]$Destination) {
    if (Test-Path -LiteralPath $Destination) {
        if ((Get-FileHash -LiteralPath $Source).Hash -ne (Get-FileHash -LiteralPath $Destination).Hash) {
            throw "An existing component differs. Refusing to overwrite: $Destination"
        }
    } else {
        Copy-Item -LiteralPath $Source -Destination $Destination
    }
}
try {
    $ff = Fetch-Verified "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip" "ffmpeg-9.1-essentials_build.zip" "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd"
    $ffdir = Join-Path $CacheDir "ffmpeg-9.1"
    Expand-Archive -LiteralPath $ff -DestinationPath $ffdir -Force
    foreach ($name in @("ffmpeg.exe","ffprobe.exe")) {
        $f = Get-ChildItem -LiteralPath $ffdir -Recurse -File -Filter $name | Select-Object -First 1
        if (-not $f) { throw "Missing $name" }
        Copy-Verified $f.FullName (Join-Path $BinDir $name)
    }
    $wh = Fetch-Verified "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip" "whisper-b5907-x64.zip" "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b"
    $whdir = Join-Path $CacheDir "whisper-b5907"
    Expand-Archive -LiteralPath $wh -DestinationPath $whdir -Force
    $exe = Get-ChildItem -LiteralPath $whdir -Recurse -File -Filter "whisper-cli.exe" | Select-Object -First 1
    if (-not $exe) { throw "Missing whisper-cli.exe" }
    foreach ($f in (Get-ChildItem -LiteralPath $exe.DirectoryName -File | Where-Object { $_.Name -eq "whisper-cli.exe" -or $_.Extension -eq ".dll" })) {
        Copy-Verified $f.FullName (Join-Path $BinDir $f.Name)
    }
    $model = Fetch-Verified "https://huggingface.co/ggerganov/whisper.cpp/resolve/80da2d8bfee42b0e836fc3a9890373e5defc00a6/ggml-tiny.bin" "ggml-tiny.bin" "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21"
    Copy-Verified $model (Join-Path $BinDir "ggml-tiny.bin")
    Write-Host "Media components verified: $BinDir"
} finally {
    if ($OwnCache -and (Test-Path -LiteralPath $CacheDir)) { Remove-Item -LiteralPath $CacheDir -Recurse -Force }
}

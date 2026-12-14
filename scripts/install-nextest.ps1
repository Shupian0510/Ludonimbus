# Puts cargo-nextest next to cargo. It runs several Rust tests at once: for pull
# requests on Windows (ci.yml), and on your own computer (docs/testing.md).
#
# Usage:
#   ./scripts/install-nextest.ps1
#   ./scripts/install-nextest.ps1 -Folder C:\Tools     # somewhere else on your PATH
param(
    [string]$Folder = (Split-Path (Get-Command cargo).Source),
    [string]$Version = "0.9.152",
    # SHA-256 of the official cargo-nextest-<version>-x86_64-pc-windows-msvc.zip (GitHub release asset digest).
    [string]$Sha256 = "cc6bf4b6a7ac18e462cd6c9bae67e26921b888249c2988c6acabf3df387ed9d6"
)
$ErrorActionPreference = "Stop"
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("nextest-" + [guid]::NewGuid())
New-Item -ItemType Directory $tmp | Out-Null
try {
    $zip = Join-Path $tmp "nextest.zip"
    $url = "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-$Version/cargo-nextest-$Version-x86_64-pc-windows-msvc.zip"
    curl.exe -fsSL --retry 3 -o $zip $url
    if ($LASTEXITCODE -ne 0) { throw "Couldn't download $url" }
    $hash = (Get-FileHash $zip -Algorithm SHA256).Hash
    if ($hash -ne $Sha256) { throw "cargo-nextest download checksum mismatch: $hash" }
    Expand-Archive $zip -DestinationPath $tmp
    New-Item -ItemType Directory -Force $Folder | Out-Null
    Copy-Item (Join-Path $tmp "cargo-nextest.exe") $Folder -Force
} finally {
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
& (Join-Path $Folder "cargo-nextest.exe") nextest --version

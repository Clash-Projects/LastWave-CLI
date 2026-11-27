# Install the current source checkout with Cargo. Runtime tools are installed separately.
[CmdletBinding(SupportsShouldProcess = $true)]
param([string]$InstallRoot = (Join-Path $env:USERPROFILE '.cargo'))
$ErrorActionPreference = 'Stop'
$taskRepo = Split-Path -Parent $PSScriptRoot
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'Rust/Cargo is required. Install a Rust toolchain, then open a new terminal.'
}
$taskSource = Join-Path $taskRepo 'crates/lastwave'
if (-not (Test-Path -LiteralPath (Join-Path $taskSource 'Cargo.toml'))) {
    throw 'Run this script from a complete LastWave CLI source checkout.'
}
if ($PSCmdlet.ShouldProcess($InstallRoot, 'Build and install LastWave CLI from this checkout')) {
    cargo install --locked --path $taskSource --root $InstallRoot --force
    if ($LASTEXITCODE -ne 0) { throw 'Cargo installation failed.' }
    Write-Host "Installed to $(Join-Path $InstallRoot 'bin'). Put this directory on PATH."
    Write-Host 'Playback requires mpv, yt-dlp and Deno on PATH. Run lastwave doctor after installing them.'
}

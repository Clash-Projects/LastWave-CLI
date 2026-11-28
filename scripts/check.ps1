# Run repository checks using the installed native toolchain.
[CmdletBinding()]
param([switch]$Release)
$ErrorActionPreference = 'Stop'
$taskRoot = Split-Path -Parent $PSScriptRoot
Push-Location $taskRoot
try {
    foreach ($taskTool in @('cargo', 'rustc')) {
        if (-not (Get-Command $taskTool -ErrorAction SilentlyContinue)) { throw "$taskTool is missing. Install Rust and open a new terminal." }
    }
    cargo fmt --all --check
    if ($LASTEXITCODE -ne 0) { throw 'Formatting failed.' }
    cargo clippy --workspace --all-targets --locked -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw 'Clippy failed.' }
    cargo test --workspace --locked -- --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Tests failed.' }
    if ($Release) {
        cargo build --release --locked
        if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
    }
} finally { Pop-Location }

# Install LastWave CLI and its playback tools as one registered `lastwave` command.
# Remote one-liner:
#   irm https://raw.githubusercontent.com/Clash-Projects/LastWave-CLI/main/scripts/install.ps1 | iex
[CmdletBinding(SupportsShouldProcess = $true)]
param(
    [string]$InstallRoot = (Join-Path $env:LOCALAPPDATA 'LastWave'),
    [switch]$FromSource
)

$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 -bor [Net.ServicePointManager]::SecurityProtocol
$Repo = 'Clash-Projects/LastWave-CLI'
$UserAgent = 'LastWave-CLI-Installer'

function Get-TargetTriple {
    if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64' -or $env:PROCESSOR_ARCHITEW6432 -eq 'ARM64') {
        return 'aarch64-pc-windows-msvc'
    }
    return 'x86_64-pc-windows-msvc'
}

function Add-ToUserPath([string]$Dir) {
    $current = [Environment]::GetEnvironmentVariable('Path', 'User')
    $parts = @()
    if ($current) {
        $parts = $current -split ';' | Where-Object { $_ -and $_.Trim() -ne '' }
    }
    if (-not ($parts | Where-Object { $_.TrimEnd('\') -ieq $Dir.TrimEnd('\') })) {
        $next = ($parts + $Dir) -join ';'
        [Environment]::SetEnvironmentVariable('Path', $next, 'User')
    }
    if (-not (($env:PATH -split ';') | Where-Object { $_.TrimEnd('\') -ieq $Dir.TrimEnd('\') })) {
        $env:PATH = "$Dir;$env:PATH"
    }
    $appPathsKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths\lastwave.exe'
    New-Item -Path $appPathsKey -Force | Out-Null
    Set-ItemProperty -Path $appPathsKey -Name '(Default)' -Value (Join-Path $Dir 'lastwave.exe')
    Set-ItemProperty -Path $appPathsKey -Name 'Path' -Value $Dir
}

function Get-VerifiedAsset([string]$AssetRepo, [string]$AssetName, [string]$OutFile) {
    $rel = Invoke-RestMethod "https://api.github.com/repos/$AssetRepo/releases/latest" -Headers @{ 'User-Agent' = $UserAgent }
    $asset = $rel.assets | Where-Object { $_.name -eq $AssetName } | Select-Object -First 1
    if (-not $asset) { throw "$AssetName not found in $AssetRepo latest release" }
    $want = ($asset.digest -replace '^sha256:', '').ToLowerInvariant()
    if ($want.Length -ne 64) { throw "Missing SHA-256 digest for $AssetRepo/$AssetName" }
    Invoke-WebRequest $asset.browser_download_url -OutFile $OutFile -UseBasicParsing -Headers @{ 'User-Agent' = $UserAgent }
    $got = (Get-FileHash $OutFile -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($got -ne $want) { throw "$AssetName SHA-256 mismatch ($got != $want)" }
}

function Install-FromGitHubRelease([string]$BinDir, [string]$Target) {
    $archiveName = "lastwave-ytmusic-$Target.zip"
    try {
        $rel = Invoke-RestMethod "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ 'User-Agent' = $UserAgent }
    } catch {
        return $false
    }
    $asset = $rel.assets | Where-Object { $_.name -eq $archiveName } | Select-Object -First 1
    if (-not $asset) { return $false }

    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("lastwave-install-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $tmp -Force | Out-Null
    try {
        $zipPath = Join-Path $tmp $archiveName
        Invoke-WebRequest $asset.browser_download_url -OutFile $zipPath -UseBasicParsing -Headers @{ 'User-Agent' = $UserAgent }

        $shaAsset = $rel.assets | Where-Object { $_.name -eq "$archiveName.sha256" } | Select-Object -First 1
        if ($shaAsset) {
            $shaText = (Invoke-WebRequest $shaAsset.browser_download_url -UseBasicParsing -Headers @{ 'User-Agent' = $UserAgent }).Content
            $want = ($shaText.Trim() -split '\s+')[0].ToLowerInvariant()
            $got = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($got -ne $want) { throw "Release SHA-256 mismatch ($got != $want)" }
        }

        $stage = Join-Path $tmp 'stage'
        Expand-Archive -Path $zipPath -DestinationPath $stage -Force
        New-Item -ItemType Directory -Path $BinDir -Force | Out-Null
        foreach ($bin in @('lastwave.exe', 'mpv.exe', 'yt-dlp.exe', 'qjs.exe')) {
            $found = Get-ChildItem $stage -Filter $bin -Recurse | Select-Object -First 1
            if ($found) { Copy-Item $found.FullName (Join-Path $BinDir $bin) -Force }
        }
        return (Test-Path -LiteralPath (Join-Path $BinDir 'lastwave.exe'))
    } finally {
        Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }
}

function Install-FromSourceCheckout([string]$RootDir) {
    $repoRoot = $null
    if ($PSScriptRoot) {
        $candidate = Split-Path -Parent $PSScriptRoot
        if (Test-Path -LiteralPath (Join-Path $candidate 'crates/lastwave/Cargo.toml')) {
            $repoRoot = $candidate
        }
    }
    $tempClone = $null
    try {
        if (-not $repoRoot) {
            if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
                throw 'No GitHub release is published yet and git is not installed to build from source.'
            }
            $tempClone = Join-Path ([System.IO.Path]::GetTempPath()) ("lastwave-src-" + [guid]::NewGuid().ToString('N'))
            Write-Host "Cloning https://github.com/$Repo.git ..."
            & git clone --depth 1 "https://github.com/$Repo.git" $tempClone
            if ($LASTEXITCODE -ne 0) { throw 'git clone failed.' }
            $repoRoot = $tempClone
        }
        if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
            throw 'Rust/Cargo is required to build from source (https://rustup.rs).'
        }
        $sourceCrate = Join-Path $repoRoot 'crates/lastwave'
        & cargo install --locked --path $sourceCrate --root $RootDir --force
        if ($LASTEXITCODE -ne 0) { throw 'Cargo installation failed.' }
    } finally {
        if ($tempClone -and (Test-Path $tempClone)) {
            Remove-Item $tempClone -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

function Ensure-CompanionTools([string]$BinDir, [string]$Target) {
    $ytDest = Join-Path $BinDir 'yt-dlp.exe'
    if (-not (Test-Path $ytDest) -and -not (Get-Command yt-dlp -ErrorAction SilentlyContinue)) {
        $ytAsset = if ($Target -like 'aarch64-*') { 'yt-dlp_arm64.exe' } else { 'yt-dlp.exe' }
        Write-Host 'Installing yt-dlp (fallback & browser cookies)...'
        Get-VerifiedAsset 'yt-dlp/yt-dlp' $ytAsset $ytDest
    }
    $qjsDest = Join-Path $BinDir 'qjs.exe'
    if (-not (Test-Path $qjsDest) -and -not (Get-Command qjs -ErrorAction SilentlyContinue)) {
        Write-Host 'Installing quickjs-ng (qjs)...'
        Get-VerifiedAsset 'quickjs-ng/quickjs' 'qjs-windows-x86_64.exe' $qjsDest
    }
    $mpvDest = Join-Path $BinDir 'mpv.exe'
    if (-not (Test-Path $mpvDest) -and -not (Get-Command mpv -ErrorAction SilentlyContinue)) {
        $commonMpv = Join-Path $env:ProgramFiles 'MPV Player\mpv.exe'
        if (Test-Path $commonMpv) {
            Write-Host "Using installed mpv at $commonMpv (adding folder to user PATH)."
            Add-ToUserPath (Split-Path -Parent $commonMpv)
            return
        }
        if (Get-Command winget -ErrorAction SilentlyContinue) {
            Write-Host 'Installing mpv via winget...'
            & winget install --id mpv.net -e --silent --accept-package-agreements --accept-source-agreements 2>$null | Out-Null
            if (-not (Get-Command mpv -ErrorAction SilentlyContinue)) {
                & winget install --id shinchiro.mpv -e --silent --accept-package-agreements --accept-source-agreements 2>$null | Out-Null
            }
        }
        if (-not (Get-Command mpv -ErrorAction SilentlyContinue) -and $Target -eq 'x86_64-pc-windows-msvc') {
            $sevenZip = (Get-Command 7z -ErrorAction SilentlyContinue).Source
            if (-not $sevenZip) { $sevenZip = Join-Path $env:ProgramFiles '7-Zip\7z.exe' }
            if (Test-Path $sevenZip) {
                Write-Host 'Installing verified mpv build...'
                $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("lastwave-mpv-" + [guid]::NewGuid().ToString('N'))
                New-Item -ItemType Directory -Path $tmp -Force | Out-Null
                try {
                    $arc = Join-Path $tmp 'mpv.7z'
                    Invoke-WebRequest 'https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261111/mpv-x86_64-v3-20261111-git-bcde6b93cc.7z' -OutFile $arc -UseBasicParsing
                    $hash = (Get-FileHash $arc -Algorithm SHA256).Hash.ToLowerInvariant()
                    if ($hash -ne '804e18a59dc556c00dacac17e2aa4e6ed9aedd6dd985783b22b62efabaab141e') {
                        throw "Unexpected mpv archive hash: $hash"
                    }
                    & $sevenZip x $arc "-o$tmp" -y | Out-Null
                    $exe = Get-ChildItem $tmp -Filter mpv.exe -Recurse | Select-Object -First 1
                    if ($exe) { Copy-Item $exe.FullName $mpvDest -Force }
                } finally {
                    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
                }
            } else {
                Write-Warning 'mpv was not found. Install mpv (e.g. `winget install shinchiro.mpv`) and run `lastwave doctor`.'
            }
        }
    }
}

$target = Get-TargetTriple
$binDir = Join-Path $InstallRoot 'bin'
$actionDesc = "Install LastWave CLI ($target), companion tools, and register lastwave on PATH"
$shouldRun = if ($PSCmdlet) {
    $PSCmdlet.ShouldProcess($binDir, $actionDesc)
} elseif ($WhatIfPreference) {
    Write-Host "What if: Performing the operation `"$actionDesc`" on target `"$binDir`"."
    $false
} else {
    $true
}

if ($shouldRun) {
    $installedFromRelease = $false
    if (-not $FromSource) {
        Write-Host "Checking GitHub Releases ($Repo) for $target..."
        $installedFromRelease = Install-FromGitHubRelease $binDir $target
    }
    if (-not $installedFromRelease) {
        Write-Host 'Building LastWave CLI from source...'
        Install-FromSourceCheckout $InstallRoot
    }
    Ensure-CompanionTools $binDir $target
    Add-ToUserPath $binDir
    $exe = Join-Path $binDir 'lastwave.exe'
    $ver = & $exe --version
    Write-Host "Registered: $ver ($exe)"
    Write-Host "Run 'lastwave' in any terminal to launch (open a new terminal if your current shell has not reloaded PATH)."
}

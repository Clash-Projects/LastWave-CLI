# Install LastWave CLI

Use a truecolor terminal; 80×24 is the minimum practical size. Text icons and block
artwork work without a Nerd Font or image protocol.

**No npm or Node.js installation is required.** LastWave is a native Rust application.
Release archives do not require Rust or a compiler; source builds do. For playback,
install `mpv` and put it on PATH. Primary YouTube Music streams resolve natively via
InnerTube and an embedded QuickJS (`.qbc`) cipher; `yt-dlp` and `quickjs-ng` (`qjs`)
are optional on PATH for fallback stream resolution and browser cookie import (Deno is not
required). The account-free `lastwave demo` needs none of these tools.

## One-command install

Install `lastwave`, companion tools (`mpv`, `yt-dlp`, `qjs`), and register `lastwave` on `PATH`:

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/Clash-Projects/LastWave-CLI/main/scripts/install.ps1 | iex
```

**macOS & Linux:**

```sh
curl -fsSL https://raw.githubusercontent.com/Clash-Projects/LastWave-CLI/main/scripts/install.sh | sh
```

## From source

Install Rust 1.90 or newer and the native C/C++ build tools for your platform. Windows
requires the MSVC toolchain and Windows SDK. Linux builds need a C compiler, CMake,
pkg-config and the OpenSSL development package. Use a full checkout that includes `vendor/`:

```sh
git clone https://github.com/Clash-Projects/LastWave-CLI.git
cd LastWave-CLI
cargo build --release --locked -p lastwave
```

Install the current source into Cargo's bin directory:

```sh
sh scripts/install.sh
```

Windows PowerShell:

```powershell
.\scripts\install.ps1
```

Use `--root DIRECTORY` on Unix or `-InstallRoot DIRECTORY` on Windows to choose another
installation root. `--dry-run` or `-WhatIf` prints the plan. These scripts build only this
checkout and do not install dependencies or modify your PATH.

## Release archives

Download the archive matching your OS and CPU from
[GitHub Releases](https://github.com/Clash-Projects/LastWave-CLI/releases). Archive names are:

| Platform | Archive |
| --- | --- |
| Linux x86_64 | `lastwave-ytmusic-x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | `lastwave-ytmusic-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Intel | `lastwave-ytmusic-x86_64-apple-darwin.tar.gz` |
| macOS Apple silicon | `lastwave-ytmusic-aarch64-apple-darwin.tar.gz` |
| Windows x86_64 | `lastwave-ytmusic-x86_64-pc-windows-msvc.zip` |
| Windows ARM64 | `lastwave-ytmusic-aarch64-pc-windows-msvc.zip` |

Compare the archive's SHA-256 hash with its `.sha256` file or `SHA256SUMS` before extracting. On Linux use
`sha256sum`, on macOS `shasum -a 256`, or in PowerShell:

```powershell
Get-FileHash .\lastwave-ytmusic-x86_64-pc-windows-msvc.zip -Algorithm SHA256
```

Extract it and put `lastwave` or `lastwave.exe` in a directory on PATH. The binary does
not bundle the external playback tools. Automatic self-updates are disabled in v1.0.0;
replace the binary manually or rerun the source installer.

## Playback tools and first run

Install `mpv` using your package manager and make it available on PATH. Optionally install
`yt-dlp` (2025.11.12 or newer) and `quickjs-ng` (`qjs`) for fallback stream resolution
and browser cookie import. Deno is not required.

```sh
lastwave --version
lastwave demo
lastwave doctor --offline
lastwave doctor
lastwave
```

`demo` is a sample interface with no audio or account requests. YouTube Music browsing
works signed out; use `lastwave login ytmusic` for library access. Chromium browser imports
on Windows can require closing the browser. `lastwave logout ytmusic` removes the saved
sign-in. [Security](SECURITY.md) describes credential storage.

Run `lastwave --help` for commands. `doctor --offline` checks local prerequisites without
online probes. The full `doctor` performs online probes, so a missing network
can produce a nonzero result even when the program is installed correctly. Consult
[PROGRESS.md](PROGRESS.md) for the platform checks actually performed for this build.

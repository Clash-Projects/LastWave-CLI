# Baseline verification

Recorded 2026-11-28 on the local Windows host. This report distinguishes dependency checks from application behavior. **No successful Lastwave CLI application build or playback has been established yet.**

## Source identity

The untouched terminal reference is checked out recursively outside the public repository at revision `4b86401369e1d9a1c23b7c5f72e3e8b35b3fd3ea`. Its workspace declares version 0.5.3, Rust 1.90 and edition 2024. Its two dependency submodules are pinned at `5f301423104ca46471394b143ebc5dc215c176ce` (Spotify dependency, scheduled for removal) and `6c66fc09285e2aa45c88e7a2158218c2858359b1` (terminal image dependency). `git diff --exit-code` returned 0: tracked source remains unchanged. Raw build/environment/test logs are stored in the private local baseline checkout rather than published with source or credentials.

Commands below run from that checkout. Package names and brand-specific environment variables are expressed with the planned Lastwave aliases; these are reference commands, not an installation claim for the current public repository.

## Verified environment

| Component | Observed result | Status |
| --- | --- | --- |
| Operating system | Microsoft Windows 10.0.26200, X64 | **verified** |
| Rust | 1.100.1, commit `20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`, LLVM 23.1.5, x86_64-pc-windows-msvc | **verified**, `rustc -Vv` |
| Cargo | 1.100.1 (3acc79c0c, 2026-11-05) | **verified**, `cargo -V` |
| mpv | v0.42.0-38-gbcde6b93c, built 2026-11-11 | **verified**, `mpv --version` |
| yt-dlp | 2026.08.19 | **verified**, `yt-dlp --version`; newer than requested minimum |
| Deno | 2.9.8; V8 15.0.245.2-rusty; TypeScript 6.0.3 | **verified**, `deno --version` |
| Linux / macOS | No local runtime available | **unverified** |

Rust executables are in the user's Cargo bin directory; mpv and Deno are in the per-user LastWave tools directory. Commands extend their process PATH to include those directories. No cookies or account credentials were used for these checks.

## Application command results

| Command | Observed result | Status |
| --- | --- | --- |
| `cargo build --locked --no-default-features --features ytmusic` | Failed compiling dependency build scripts because MSVC `link.exe` was not found; project code not reached | **unverified**, initial attempt failed |
| `cargo test --workspace --locked` | Exit 101 at dependency build scripts with missing `link.exe`; no tests executed | **unverified**, initial attempt failed |
| `cargo run --locked --no-default-features --features ytmusic -- demo` | Build failed with the same missing linker before demo launch | **unverified**, initial attempt failed |

Native Visual C++ tools and Windows SDK installation is in progress. The first attempts preserve evidence of the initial environment; retries after installation will be appended below. The reference is Unix-oriented: even a working linker will not itself establish Windows compatibility. Known source inspection blockers include unguarded Unix mpv sockets/file descriptors, Linux-style browser discovery on Windows and Unix-only player test fixtures.

## Runtime dependency check

`mpv --no-config --no-video --ao=null --length=0.25 av://lavfi:sine=frequency=440:duration=1` completed with exit 0. mpv reported a generated 44.1 kHz mono s16 PCM source and a null output at 44.1 kHz s16. This verifies the installed decoder/filter runtime can process a short local tone. It does not verify Lastwave, audio hardware, audible output, lossless files, exclusive mode, bit-perfect output or a soak test.

## Evidence files and remaining gates

Local raw logs: `baseline-environment.log`, `baseline-build.log`, `baseline-tests.log`, `baseline-demo.log`, `baseline-mpv-null.log`. These are outside this repository.

Pending: a post-install untouched build/test/demo retry; an account-free demo/fake-test fallback if the full build is platform-blocked; Linux and macOS builds; all real application playback, network service checks and long-running audio tests. No tests have been deleted, skipped by this work or weakened to obtain a pass.

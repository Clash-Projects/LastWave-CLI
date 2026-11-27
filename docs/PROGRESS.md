# Progress

Updated 2026-11-28 (Asia/Kolkata).

## Current phase

First alpha integration and release verification. The local implementation has been imported in focused commits; the final gates below remain in progress until their results are recorded.

## Implemented

- YouTube Music terminal browsing, search, albums, artists, playlists, library, queue, radio and lyrics.
- Six themes, custom live TOML palette reload, keyboard/mouse controls and an account-free demo.
- Shared mpv playback with Unix sockets and Windows named pipes plus kill-on-close process supervision.
- Local metadata scanning, conservative recording matching, Subsonic and Jellyfin adapters; owned sources currently use CLI commands.
- Owned-file processing controls, source/output telemetry and guarded direct/exclusive output requests.
- Windows DPAPI sign-in storage, macOS Keychain support and protected Unix files. Signed-in stream resolution uses disposable cookie snapshots.
- Read-only offline/online doctor checks, source installers and four-target release packaging.

## Evidence already obtained

- Windows Rust 1.100.1: the preceding workspace run passed 294 tests, with 8 explicitly ignored online/keychain tests. New regression tests are being rerun for the alpha tree.
- `cargo check --workspace --all-targets` passed after versioning to `0.1.0-alpha.1`.
- All five opt-in signed-out live YouTube Music tests passed: home/suggestions, search, albums, artists, radio and lyrics. Command: `cargo test -p lastwave-ytmusic --test live --locked -- --ignored --test-threads=1`.
- Source tests passed 14 cases, including real local metadata and loopback HTTP servers. Configured real music servers remain unverified.
- Generated FLAC decoder tests cover 16-bit/44.1 kHz, 24-bit/96 kHz and 24-bit/192 kHz through real mpv with null output.
- Compact 80x24 and wide 120x36 text snapshots of seven main views were inspected. Harness results are tested with fakes only.

## Gates in progress

- Final formatting, strict workspace Clippy, complete workspace tests, demo-only configuration and Windows release build.
- Dependency advisory audit and Linux/macOS native CI.
- One-hour real mpv FLAC decoder/IPC soak with null output, process CPU/memory sampling and orphan-process checks. Null output does not verify audio hardware.
- Checksummed release archives and first prerelease publication.

## Alpha limits

- Signed-in/Premium YouTube Music, account mutations and brand-account selection require own-account verification.
- Real Subsonic/Jellyfin servers and native exclusive/bit-perfect hardware output remain unverified.
- Windows native media keys use the fallback; Linux/macOS runtime integration requires separate native checks.
- Owned-source TUI integration, crossfade, EQ presets, separate pitch, scrobbling, presence, local playlists, statistics, romanization, automix and offline downloads are deferred. See `PARITY.md` for per-feature decisions.
- The updater remains disabled; install release archives manually or build from source.

## Verification vocabulary

**verified** means a real command/behavior ran successfully on the named platform. **tested with fakes only** means a fixture/mock/harness passed. **unverified** means not run or not established by available evidence. Compilation and null output never establish audible or bit-perfect hardware playback.

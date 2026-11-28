# Progress

Updated 2026-11-28 (Asia/Kolkata).

## Current phase

Alpha 0.1.0-alpha.1 release validation. The three-platform source CI and the original
four-target bundle passed; the release workflow has now been expanded to add ARM64 Linux
and Windows packages, which are pending final build and checksum validation.

## Implemented

- YouTube Music terminal browsing, search, albums, artists, playlists, library, queue, radio and lyrics.
- Six themes, custom live TOML palette reload, keyboard/mouse controls and an account-free demo.
- Shared mpv playback with Unix sockets and Windows named pipes plus kill-on-close process supervision.
- Local metadata scanning, conservative recording matching, Subsonic and Jellyfin adapters; owned sources currently use CLI commands.
- Owned-file processing controls, source/output telemetry and guarded direct/exclusive output requests.
- Windows DPAPI sign-in storage, macOS Keychain support and protected Unix files. Signed-in stream resolution uses disposable cookie snapshots.
- Read-only offline/online doctor checks and source installers. Release packages cover
  x86_64 and ARM64 Linux and Windows plus Intel and Apple silicon macOS.

## Evidence already obtained

- Cross-platform CI passed on the release candidate: formatting, strict Clippy, workspace tests, demo-only configuration and release builds succeeded on Windows x64, Linux x64 and macOS ARM64. [CI run](https://github.com/Pyrexus/LastWave-CLI/actions/runs/46077931315).
- The original four-target package run passed; the refreshed four-target bundle for the release candidate passed checksum validation and local Windows `--version`/`--help` checks. [Package run](https://github.com/Pyrexus/LastWave-CLI/actions/runs/46096977995).
- `cargo check --workspace --all-targets` and the local Windows workspace tests passed after versioning to `0.1.0-alpha.1`.
- All five opt-in signed-out live YouTube Music tests passed: home/suggestions, search, albums, artists, radio and lyrics. Command: `cargo test -p lastwave-ytmusic --test live --locked -- --ignored --test-threads=1`.
- Source tests passed 14 cases, including real local metadata and loopback HTTP servers. Configured real music servers remain unverified.
- Generated FLAC decoder tests cover 16-bit/44.1 kHz, 24-bit/96 kHz and 24-bit/192 kHz through real mpv with null output.
- Compact 80x24 and wide 120x36 text snapshots of seven main views were inspected. Harness results are tested with fakes only.

## Release gates in progress

- The expanded ARM64 Linux and Windows jobs must pass their native build and CLI smoke checks.
- Verify the six archives and checksums, then publish the prerelease.

## Alpha limits

- Signed-in/Premium YouTube Music, account mutations and brand-account selection require own-account verification.
- Real Subsonic/Jellyfin servers and native exclusive/bit-perfect hardware output remain unverified.
- Windows native media keys use the fallback; Linux/macOS runtime integration requires separate native checks.
- Owned-source TUI integration, crossfade, EQ presets, separate pitch, scrobbling, presence, local playlists, statistics, romanization, automix and offline downloads are deferred. See `PARITY.md` for per-feature decisions.
- The updater remains disabled; install release archives manually or build from source.

## Verification vocabulary

**verified** means a real command/behavior ran successfully on the named platform. **tested with fakes only** means a fixture/mock/harness passed. **unverified** means not run or not established by available evidence. Compilation and null output never establish audible or bit-perfect hardware playback.

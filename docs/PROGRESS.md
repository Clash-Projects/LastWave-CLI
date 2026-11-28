# Progress

Updated 2026-11-28 (Asia/Kolkata).

## Current phase

Preparing the first public release, `1.0.0`. Source CI and all six native packaging
targets passed for the alpha candidate at `568c3fa`. The final version requires its own
CI/build results and bundle review; those alpha binaries are not being relabeled as
`1.0.0`.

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

- Cross-platform CI passed for `568c3fa`: formatting, strict Clippy, workspace tests, demo-only configuration and release builds succeeded on Windows x64, Linux x64 and macOS ARM64. The Windows UI snapshot test passed on rerun. [CI run](https://github.com/Pyrexus/LastWave-CLI/actions/runs/46098994388).
- All six native package jobs passed for `568c3fa`, including ARM64 Windows and Linux, and the combined checksum job passed. Each target ran `--version` and `--help` on its matching runner. The final bundle's local download/contents review was not completed in that session. [Six-target package run](https://github.com/Pyrexus/LastWave-CLI/actions/runs/46101319277).
- The earlier four-target bundle passed local checksum and archive-content validation plus Windows `--version`/`--help` checks. [Earlier package run](https://github.com/Pyrexus/LastWave-CLI/actions/runs/46096977995).
- `cargo check --workspace --all-targets` and the local Windows workspace tests passed after versioning to `0.1.0-alpha.1`.
- All five opt-in signed-out live YouTube Music tests passed: home/suggestions, search, albums, artists, radio and lyrics. Command: `cargo test -p lastwave-ytmusic --test live --locked -- --ignored --test-threads=1`.
- Source tests passed 14 cases, including real local metadata and loopback HTTP servers. Configured real music servers remain unverified.
- Generated FLAC decoder tests cover 16-bit/44.1 kHz, 24-bit/96 kHz and 24-bit/192 kHz through real mpv with null output.
- Compact 80x24 and wide 120x36 text snapshots of seven main views were inspected. Harness results are tested with fakes only.

## Final 1.0.0 release gates

- Set the workspace/lockfile version to `1.0.0` and finish the README and release notes.
- Run source CI and build all six packages from the final source commit.
- Verify the six archives, their individual sidecars and `SHA256SUMS`; inspect bundled
  files and smoke-check the matching local binary.
- Publish the regular `v1.0.0` release with notes and all thirteen assets, then verify
  the public release metadata and checksum manifest.

## Release limits

- Signed-in/Premium YouTube Music, account mutations and brand-account selection require own-account verification.
- Real Subsonic/Jellyfin servers and native exclusive/bit-perfect hardware output remain unverified.
- Windows native media keys use the fallback; Linux/macOS runtime integration requires separate native checks.
- Owned-source TUI integration, crossfade, EQ presets, separate pitch, scrobbling, presence, local playlists, statistics, romanization, automix and offline downloads are deferred. See `PARITY.md` for per-feature decisions.
- The updater remains disabled; install release archives manually or build from source.

## Verification vocabulary

**verified** means a real command/behavior ran successfully on the named platform. **tested with fakes only** means a fixture/mock/harness passed. **unverified** means not run or not established by available evidence. Compilation and null output never establish audible or bit-perfect hardware playback.

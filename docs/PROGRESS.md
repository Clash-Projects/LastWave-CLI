# Progress

Updated 2026-11-28 (Asia/Kolkata).

## Current phase

The first public release, `1.0.0`, has completed source CI, six-platform native builds
and local bundle verification. Release binaries were built from `c8644da`; the release
tag adds only the final verification records in this file and the release notes.
Archive documentation was refreshed with those records while preserving every
executable byte and Unix executable permission. Publication and downloadable assets
are recorded on the [v1.0.0 release](https://github.com/Pyrexus/LastWave-CLI/releases/tag/v1.0.0).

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

- Final `1.0.0` source CI passed on Windows x64, Linux x64 and macOS ARM64: formatting, strict Clippy, workspace tests, demo-only configuration and optimized release builds. [CI run 46103677424](https://github.com/Pyrexus/LastWave-CLI/actions/runs/46103677424).
- All six `1.0.0` native package jobs and the combined checksum job passed. Each target ran `--version` and `--help` on its matching architecture. [Package run 46103678474](https://github.com/Pyrexus/LastWave-CLI/actions/runs/46103678474).
- Local review verified all six archives and seven checksum files, exact bundled documentation, PE/ELF/Mach-O CPU architecture and Unix executable bits. Windows x64 returned `lastwave 1.0.0 (ytmusic)`, displayed CLI help and returned the documented manual-update guidance. Refreshed archive docs retain the tested binary bytes; the final SHA-256 manifest and all sidecars were regenerated and verified.
- Local `cargo fmt --all --check` and locked workspace metadata passed. `cargo test -p lastwave-core --locked` passed 20 tests; one login-keychain test was ignored by its existing platform gate.

### Earlier implementation validation

- Cross-platform CI passed for `568c3fa`: formatting, strict Clippy, workspace tests, demo-only configuration and release builds succeeded on Windows x64, Linux x64 and macOS ARM64. The Windows UI snapshot test passed on rerun. [CI run](https://github.com/Pyrexus/LastWave-CLI/actions/runs/46098994388).
- All six native package jobs passed for `568c3fa`, including ARM64 Windows and Linux, and the combined checksum job passed. Each target ran `--version` and `--help` on its matching runner. The final bundle's local download/contents review was not completed in that session. [Six-target package run](https://github.com/Pyrexus/LastWave-CLI/actions/runs/46101319277).
- The earlier four-target bundle passed local checksum and archive-content validation plus Windows `--version`/`--help` checks. [Earlier package run](https://github.com/Pyrexus/LastWave-CLI/actions/runs/46096977995).
- `cargo check --workspace --all-targets` and the local Windows workspace tests passed after versioning to `0.1.0-alpha.1`.
- All five opt-in signed-out live YouTube Music tests passed: home/suggestions, search, albums, artists, radio and lyrics. Command: `cargo test -p lastwave-ytmusic --test live --locked -- --ignored --test-threads=1`.
- Source tests passed 14 cases, including real local metadata and loopback HTTP servers. Configured real music servers remain unverified.
- Generated FLAC decoder tests cover 16-bit/44.1 kHz, 24-bit/96 kHz and 24-bit/192 kHz through real mpv with null output.
- Compact 80x24 and wide 120x36 text snapshots of seven main views were inspected. Harness results are tested with fakes only.

## Final 1.0.0 release review

- Workspace metadata and all seven lockfile package versions are `1.0.0`.
- README, prerequisites, commands, keybindings and release notes are complete.
- Three-platform source CI and six-platform package builds passed at `c8644da`.
- Archive contents, binary architecture, permissions and SHA-256 files passed local review.
- The regular release contains six archives, six individual sidecars and `SHA256SUMS`.
  See the release page for the final publication record and checksum manifest.

## Release limits

- Signed-in/Premium YouTube Music, account mutations and brand-account selection require own-account verification.
- Real Subsonic/Jellyfin servers and native exclusive/bit-perfect hardware output remain unverified.
- Windows native media keys use the fallback; Linux/macOS runtime integration requires separate native checks.
- Owned-source TUI integration, crossfade, EQ presets, separate pitch, scrobbling, presence, local playlists, statistics, romanization, automix and offline downloads are deferred. See `PARITY.md` for per-feature decisions.
- The updater remains disabled; install release archives manually or build from source.

## Verification vocabulary

**verified** means a real command/behavior ran successfully on the named platform. **tested with fakes only** means a fixture/mock/harness passed. **unverified** means not run or not established by available evidence. Compilation and null output never establish audible or bit-perfect hardware playback.

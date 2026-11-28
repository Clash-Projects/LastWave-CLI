# Changelog

## 1.0.0 — 2026-11-28

First public release of LastWave CLI.

### Music and interface

- YouTube Music browsing, search, albums, artists, playlists, library, queue controls,
  shuffle, repeat, radio and synced/plain lyrics.
- Keyboard and mouse navigation, a command palette and an account-free demo.
- Six built-in themes, live settings preview, custom TOML palette reload, cover-derived
  accents, text icons and block-artwork fallbacks.

### Owned audio and platform support

- Local music scanning with metadata, Subsonic-compatible and Jellyfin adapters, and
  conservative recording matching. Owned sources use CLI commands in this release.
- Owned-file playback and inspection, output-device selection, parametric EQ,
  normalization, playback speed, silence skipping and a sleep timer.
- Source/output telemetry and guarded direct/exclusive output requests that reject
  incompatible processing options.
- Supervised mpv playback over Unix sockets and native Windows named pipes.
- Per-user DPAPI-protected Windows sign-ins, macOS Keychain support, protected Unix
  files and disposable browser cookie exports.

### Installation and documentation

- Release archives for x86_64 and ARM64 on Windows, Linux and macOS, with individual
  SHA-256 files and a combined checksum manifest.
- Local source installers, offline/online diagnostics and a redesigned README with
  prerequisites, installation steps, commands and keybindings. Node.js/npm is not required.

### Known limits

- Automatic self-updates remain disabled; replace the release binary manually or
  rebuild from source.
- Signed-in/Premium YouTube Music, account changes, real Subsonic/Jellyfin servers and
  native exclusive/bit-perfect hardware output still need separate live verification.
- Windows native media keys use the fallback. Owned-source TUI integration, crossfade,
  EQ presets, separate pitch, scrobbling, presence and offline downloads are deferred.
- YouTube streams are lossy. Decoder tests and build smoke checks do not establish
  audible or bit-perfect hardware playback.

See [release notes](docs/releases/1.0.0.md), [verification evidence](docs/PROGRESS.md)
and the [feature inventory](docs/PARITY.md) for details.

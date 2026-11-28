# Changelog

## 0.1.0-alpha.1 — 2026-11-28

First public alpha of LastWave CLI.

- Rust terminal app with YouTube Music browsing, search, albums, artists, playlists,
  library, queue controls, lyrics and account-free demo mode.
- Native Windows named-pipe mpv control with child-process supervision, alongside the
  Unix transport.
- Six built-in themes, live settings preview, custom TOML palette reload, cover-derived
  accents, text-icon and block-artwork fallbacks.
- Per-user DPAPI-protected Windows sign-ins, plaintext migration, and isolated browser
  cookie-export files. macOS Keychain remains available.
- Read-only dependency/service diagnostics, source install scripts, and manual release
  packaging for x86_64 and ARM64 on Windows and Linux, plus Intel and Apple silicon macOS.
- Each target is built and smoke-checked on a matching GitHub-hosted runner; hardware
  playback is not implied.

Alpha validation and feature limits are recorded in [docs/PROGRESS.md](docs/PROGRESS.md)
and [docs/PARITY.md](docs/PARITY.md). Availability in source is not a claim of native
hardware or online playback validation. YouTube streams are lossy. Owned lossless sources,
exclusive output and verified bit-perfect playback are tracked separately there.

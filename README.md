<p align="center"><img src="assets/wordmark.svg" width="600" alt="LastWave CLI"></p>

<p align="center"><strong>Your music. One terminal.</strong><br>Rust · YouTube Music · Your lossless library</p>

<p align="center">
  <a href="https://github.com/Pyrexus/LastWave-CLI"><img src="https://img.shields.io/badge/status-in_development-65d6c4?style=flat-square" alt="In development"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-65d6c4?style=flat-square" alt="MIT license"></a>
  <a href="docs/PROGRESS.md">Progress</a> · <a href="docs/PARITY.md">Feature plan</a> · <a href="docs/ARCHITECTURE.md">Architecture</a>
</p>

LastWave CLI is the terminal sibling of LastWave Desktop. The goal is a focused music experience: fast browsing, a queue you can control, lyrics that follow the music, and honest information about what reaches your audio device.

**This repository is under active construction. There is no stable release or verified cross-platform playback yet.** Evidence and limitations are recorded in [the progress log](docs/PROGRESS.md).

## Direction

- YouTube Music discovery, search, albums, artists, playlists, radio and lyrics, including signed-out browsing.
- Local music and user-configured Subsonic and Jellyfin servers for owned FLAC and Hi-Res audio.
- Precise output controls, source/output telemetry and a bit-perfect mode that disables processing.
- An original terminal interface with keyboard and mouse control, accessible fallbacks, and configurable themes.
- Windows, Linux and macOS support, verified separately on each platform.

YouTube Music streams are lossy. A lossless badge must describe the actual source; bit-perfect output must be supported by measured output state. Higher sample rates alone do not improve a lossy stream.

## Development

The build, test and runtime instructions will be added as each baseline gate passes. Until then, consult [PROGRESS.md](docs/PROGRESS.md) before treating any planned feature as available. Never submit browser cookies, account tokens or private server credentials in issues.

## Contributing

Small, tested changes are welcome. Include the command you ran, its result and the platform you used. Keep credentials out of fixtures and logs. Report crashes with redacted diagnostics and reproduction steps.

## License

MIT. See [LICENSE](LICENSE) and [NOTICE](NOTICE) for retained copyright notices.

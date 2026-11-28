<p align="center"><img src="assets/wordmark.svg" width="600" alt="LastWave CLI"></p>

<p align="center"><strong>Your music. One terminal.</strong><br>Rust · YouTube Music · Your lossless library</p>

<p align="center">
  <a href="https://github.com/Pyrexus/LastWave-CLI/releases"><img src="https://img.shields.io/badge/release-alpha-65d6c4?style=flat-square" alt="Alpha release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-65d6c4?style=flat-square" alt="MIT license"></a>
  <a href="docs/PROGRESS.md">Progress</a> · <a href="docs/PARITY.md">Feature plan</a> · <a href="docs/ARCHITECTURE.md">Architecture</a>
</p>

LastWave CLI brings YouTube Music to your terminal: browse, search, build a queue and follow lyrics with keyboard or mouse. Its companion audio commands play your owned files and user-configured music servers through the same supervised mpv engine.

**0.1.0-alpha.1 is the first testing release.** Platform checks and remaining limits are recorded in [the progress log](docs/PROGRESS.md). Signed-in account operations and exclusive hardware output need testing on your own account and audio device.

## Features

- YouTube Music discovery, search, albums, artists, playlists, radio and lyrics, including signed-out browsing.
- Local music and user-configured Subsonic and Jellyfin servers for owned FLAC and Hi-Res audio.
- Audio device enumeration, observed decoder/output telemetry, parametric EQ, normalization, speed, silence removal and a sleep timer for owned-file playback.
- Exclusive/direct output requests reject sample-altering processing. Hardware bit-perfect output remains unverified.
- An original terminal interface with keyboard and mouse control, accessible fallbacks, and configurable themes.
- Six built-in palettes including black and light, live settings previews and custom TOML themes.
- Native Windows named-pipe playback transport and Unix socket transport for Linux and macOS.

YouTube Music streams are lossy. A lossless badge must describe the actual source; bit-perfect output must be supported by measured output state. Higher sample rates alone do not improve a lossy stream.

## Get started

Install **Rust 1.90+** with native build tools, **mpv**, **yt-dlp** and **Deno**, then:

```sh
git clone https://github.com/Pyrexus/LastWave-CLI.git
cd LastWave-CLI
cargo build --release --locked -p lastwave
```

Run `target/release/lastwave` (`target/release/lastwave.exe` on Windows), or install it onto your Cargo PATH:

```sh
cargo install --locked --path crates/lastwave
lastwave demo                  # sample interface, no account or playback
lastwave doctor --offline      # tools, saved sign-in, source config and devices
lastwave                       # open YouTube Music
lastwave login ytmusic         # optional: your library and likes
```

The TUI opens signed out. `/` searches, `Space` controls playback, `?` opens help, and `Ctrl+C` exits. See [keybindings](docs/KEYBINDINGS.md) for context-specific controls.

[Installation and release archives](docs/INSTALL.md) · [Configuration](docs/CONFIGURATION.md) · [Themes](docs/THEMES.md) · [Owned sources](docs/OWNED_SOURCES.md) · [Audio controls](docs/AUDIO.md)

## Release downloads

Each release provides 64-bit packages for these CPU architectures:

| Platform | Intel/AMD x86_64 | ARM64 |
| --- | --- | --- |
| Windows | `x86_64-pc-windows-msvc` | `aarch64-pc-windows-msvc` |
| macOS | `x86_64-apple-darwin` (Intel) | `aarch64-apple-darwin` (Apple silicon) |
| Linux | `x86_64-unknown-linux-gnu` | `aarch64-unknown-linux-gnu` |

Download the archive matching your CPU and operating system from [Releases](https://github.com/Pyrexus/LastWave-CLI/releases). Every archive has an individual SHA-256 file; `SHA256SUMS` covers the archives together. These packages do not claim support for 32-bit or other CPU architectures.

Owned libraries currently use `lastwave source` and `lastwave audio` commands; integration into the music browser is deferred. Scrobbling, Discord presence, crossfade, listening statistics, offline downloads and automix are also deferred; the [parity matrix](docs/PARITY.md) records each status.

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo check -p lastwave --no-default-features --locked
```

Set `LASTWAVE_REQUIRE_MPV=1` to require real mpv integration tests. Online tests are opt-in: `cargo test -p lastwave-ytmusic --test live -- --ignored`. [Release validation](docs/RELEASING.md) describes packaging and evidence. Never submit browser cookies, account tokens or private server credentials in issues.

## Contributing

Small, tested changes are welcome. Include the command you ran, its result and the platform you used. Keep credentials out of fixtures and logs. Report crashes with redacted diagnostics and reproduction steps.

## License

MIT. See [LICENSE](LICENSE) and [NOTICE](NOTICE) for retained copyright notices.

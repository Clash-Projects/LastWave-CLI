# Configuration

Settings live in `config.toml` under LastWave's config directory. On Linux and macOS this
is `$XDG_CONFIG_HOME/lastwave` or `~/.config/lastwave`. Windows uses the platform's config
directory beneath `%APPDATA%\lastwave`. The app creates the file when you save a setting.

```toml
colors = "ocean"
accent = "theme"
icons = "text"
images = "blocks"
covers = true
power_saving = "on"
normalize_volume = false
notifications = true
update_check = false
hidden_shelves = ["Covers and remixes"]
services = ["ytmusic"]
```

| Setting | Values |
| --- | --- |
| `colors` | `lastwave`, `black`, `light`, `ocean`, `ember`, `orchid`, `terminal`; omit for Auto |
| `accent` | `theme`, `green`, `violet`, `pink`, `blue`, `orange`; omit to follow cover art |
| `icons` | `text`, `nerd`; omit for detection |
| `images` | `kitty`, `sixel`, `iterm2`, `blocks`; omit for detection |
| `covers` | Boolean; defaults to `true` |
| `power_saving` | `on`, `off`; omit to follow system preferences where supported |
| `normalize_volume` | Boolean; defaults to `false` |
| `notifications` | Boolean; defaults to `true` |
| `credentials` | `keychain` or `files`; Windows defaults to DPAPI protection |
| `hidden_shelves` | Array of Home shelf titles to hide |
| `services` | Array of compiled service keys; the standard release build uses `ytmusic` |

The Settings screen previews and saves display changes live. Edit other config values
before startup. A separate `theme.toml` reloads while the app runs; see [THEMES.md](THEMES.md).

`credentials = "keychain"` uses macOS Keychain or Windows DPAPI. Linux currently stores
sign-ins in user-only files. Read [SECURITY.md](SECURITY.md) before copying a config/data
directory between machines. `LASTWAVE_LOG` sets log filtering for diagnostics; redact
private paths and account information before sharing logs. Update checks and self-install
are disabled in v1.0.0 even if `update_check = true` is present. Replace the release
binary manually or rerun the source installer to update.

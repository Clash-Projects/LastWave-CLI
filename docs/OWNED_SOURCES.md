# Owned music sources

LastWave can index folders you select and query your own Subsonic-compatible or Jellyfin server. Each source has a unique local ID, so two servers can contain the same remote track ID without sharing cache or playback identity.

Source configuration uses `[[sources]]` entries. Credentials are read from environment variables at runtime; the configuration contains their variable names. Keep the source file in the LastWave configuration directory as `sources.toml`.

```toml
[[sources]]
type = "local"
id = "my-music"
name = "My music"
roots = ['D:\Music']

[[sources]]
type = "subsonic"
id = "navidrome"
name = "Home library"
url = "https://music.example.com/"
username = "listener"
password_env = "LASTWAVE_SUBSONIC_PASSWORD"

[[sources]]
type = "jellyfin"
id = "jellyfin"
name = "Media server"
url = "https://media.example.com/"
user_id = "YOUR_JELLYFIN_USER_ID"
token_env = "LASTWAVE_JELLYFIN_TOKEN"
```

On Linux or macOS, use a local root such as `/home/me/Music` or `/Users/me/Music`. Source IDs use letters, numbers, hyphens and underscores. Server URLs need HTTPS; HTTP is accepted only for a server on loopback (`localhost` or `127.0.0.1`). Reverse-proxy URL prefixes are preserved. URLs cannot include usernames, passwords, query parameters or fragments.

Set credentials in your current terminal before opening LastWave:

```powershell
$env:LASTWAVE_SUBSONIC_PASSWORD = Read-Host 'Server password' -MaskInput
$env:LASTWAVE_JELLYFIN_TOKEN = Read-Host 'Jellyfin access token' -MaskInput
```

```bash
read -r -s -p 'Server password: ' LASTWAVE_SUBSONIC_PASSWORD
export LASTWAVE_SUBSONIC_PASSWORD
```

Use your own server and account. No public audio catalog, credential or third-party source endpoint is supplied with LastWave.

## Local files

The scanner reads audio metadata and properties from FLAC, WAV, MP3, MP4/M4A, Ogg/Vorbis, Opus, AAC, AIFF, Monkey's Audio and WavPack files. It reads title, artists and album tags, falling back to the filename for an absent title. Unavailable/corrupt files are individual scan issues; healthy files remain available. Directory symlinks are not followed. Duplicate roots are deduplicated, and a scan has a 200,000-entry bound.

Track IDs hash the canonical path and are scoped to the source ID. Moving a file changes its identity. Resolving a local item checks that its canonical path still belongs to one of the configured folders and still matches the selected ID.

## Server playback

Subsonic uses the protocol's salted token authentication (`md5(password + salt)`), paginated `search3`, `getSong` item lookup and `stream` with `format=raw` to request the original file. These are the documented [Subsonic API operations](https://www.subsonic.org/pages/api.jsp).

Jellyfin uses `Items` with a user ID, item lookup, the `Authorization: MediaBrowser` header and a static audio stream. The header supports [Jellyfin 12's authentication change](https://jellyfin.org/posts/jellyfin-release-12.0/); catalog routes follow the [current server controller](https://github.com/jellyfin/jellyfin/blob/master/Jellyfin.Api/Controllers/ItemsController.cs). Tokens and signed stream URLs remain ephemeral playback material. Diagnostic `Debug` output redacts stream locations and headers.

Catalog requests use bounded timeouts, reject redirects and cap JSON responses at 8 MiB. A catalog can be searched a page at a time, up to 500 items. Authentication failures preserve a protocol/HTTP status without including secret-bearing URLs or server error bodies.

## Quality and matching

File/server metadata describes the source. The audio engine separately observes the actual decoder and output state. Unknown codec, sample rate, bit depth or channel values stay unknown. A container name or a requested stream does not establish lossless or bit-perfect output.

Automatic matching requires the normalized title, complete artist set and album to agree, with durations within two seconds. Version markers remain part of the title. Missing metadata, an alternate version or more than one matching candidate prevents an automatic match.

## Verification

On Windows, `cargo test -p lastwave-sources --lib --locked` passed ten tests on 2026-11-28. Local tests parsed generated WAV files at 16-bit/44.1 kHz and 24-bit/96 kHz, embedded tags, Unicode paths and corrupt files. Server tests used real loopback HTTP mock servers to validate authentication, pagination, stream construction, stable item lookup and redacted errors. Matching tests rejected alternate versions, missing metadata, wrong artists and ambiguous results.

`cargo clippy -p lastwave-sources --all-targets --locked -- -D warnings` passed. Server adapters are **tested with fakes only** until exercised against the listener's configured servers. Native hardware playback and exclusive/bit-perfect output require separate audio-engine evidence.

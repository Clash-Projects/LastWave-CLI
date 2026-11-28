# Feature parity and verification

Initial inventory: 2026-11-28. This is an implementation plan based on source inspection, not a shipped-feature list. For v1.0.0 features and validation, consult the [release notes](releases/1.0.0.md) and [progress log](PROGRESS.md). The inventory rows preserve the original evidence requirements; later verification and implementation decisions are recorded below. A row marked **unverified** means its stated product behavior still lacks the named end-to-end proof; compilation and fixture tests do not establish live service, device, or hardware behavior.

Priorities: **P0** required foundation/core playback; **P1** required product and audio-quality work; **P2** later desktop enhancements. Treatment: **reuse** retained behavior with regression proof; **extend** add behavior to an existing boundary; **port** bring desktop behavior into the terminal model; **drop** intentionally exclude an unrelated service or unsafe assumption. Desktop implementation details are in [desktop analysis](analysis/lastwave.md); terminal inspection is in [base analysis](analysis/base.md). Target design is in [architecture](ARCHITECTURE.md).

| Feature | Desktop behavior / product requirement | Terminal reference state | Treatment | Priority | LastWave status and required evidence |
| --- | --- | --- | --- | --- | --- | --- |
| Signed-out YouTube browsing | Browse music without requiring login | InnerTube catalog and anonymous account path exist | Reuse | P0 | **unverified** — build, anonymous live home/search/album/artist/playlist probes, then real terminal flow |
| YouTube authentication | Account-based library/likes; account switching | Browser-cookie export and validation; Windows discovery absent | Extend | P0 | **unverified** — fake expired/rejected-cookie tests; manual own-account login/logout/multi-account check without saved secrets in logs |
| Home and mood chips | Personalized shelves and mood/category browsing | Home shelves, chips, quick picks and continuation parsing exist | Reuse | P0 | **unverified** — parser tests, click/key scenarios and live home/continuation results |
| Search and suggestions | Debounced search with distinct result types | Catalog search/suggestions and fixture parsers exist | Reuse | P0 | **unverified** — fixtures, query-generation race tests and live song/album/artist/playlist searches |
| Albums and playlists | Track lists, artwork and play/shuffle actions | Paginated list loading and detail views exist | Reuse | P0 | **unverified** — continuation/error tests plus live album and large-playlist playback |
| Artist pages | Artist details, tracks and releases | Artist parsing and page view exist | Reuse | P0 | **unverified** — fixture tests, UI scenarios and live artist navigation |
| Library and likes | Saved playlists/albums/artists and liked songs | Signed-in library, likes and mutations exist | Reuse | P0 | **unverified** — fake mutations/errors and explicit own-account add/remove/reload checks |
| Queue ordering and edits | User queue, context/history and editable upcoming tracks | Actor and queue preserve user additions before context/radio | Reuse | P0 | **unverified** — retained ordering, duplicate, rapid-skip, skip-to and mutation-race tests with mpv required |
| Shuffle and repeat | Standard shuffle/repeat behavior with history | Queue shuffle/repeat modes exist | Reuse | P0 | **unverified** — deterministic queue tests and terminal controls during playback |
| Radio and autoplay | Continue from track/context with suggested music | YouTube radio/continuation feed after context exists | Reuse | P0 | **unverified** — queue/autoplay regression tests and live transition after a short context |
| Synced/plain lyrics | Follow active line and support unsynced text | Timed/plain parsing, fallback and now-playing view exist | Reuse | P0 | **unverified** — timing/scroll/seek tests, short/tiny terminal snapshots and real track comparison |
| Keyboard, mouse and command palette | Full browsing and playback controls | Substantial existing app/scenario logic | Reuse | P0 | **unverified** — harness scenarios for every action, drag/scroll/context menus and native input smoke test |
| Media keys and native now playing | Desktop media integrations | Linux/macOS integrations; Windows fallback only | Extend | P1 | **unverified** — Linux D-Bus tests, native macOS check and new Windows play/pause/skip checks |
| Original LastWave presentation | Terminal sibling with a distinct identity | Existing layout/wordmark/demo require replacement | Extend | P1 | **unverified** — inspected LastWave screenshots for every main screen at 80×24 and 120×36 |
| Six built-in themes | Multiple palettes including pure black and light | Mutable shared theme and external palette support; no six-theme picker | Extend | P1 | **unverified** — six palette validation/contrast checks, settings preview/save/revert and compact/large screens |
| Cover accents and live TOML themes | Artwork-derived accent and user theme files | Cover extraction/transitions and one-second TOML polling exist | Extend | P1 | **unverified** — real file-edit reload, malformed-file recovery, reduced-motion and contrast tests |
| Artwork and font fallbacks | Artwork with usable text controls | Kitty/Sixel/iTerm2 and half-block fallback; optional icons | Reuse | P1 | **unverified** — image/no-image and Nerd-Font/no-font runs; inspect cache/upload memory behavior |
| Reduced motion and power use | Respect OS and user preferences | Native settings/power watchers and lower tick rate exist | Extend | P1 | **unverified** — fake power/motion events, animation assertions and native behavior checks |
| YouTube stream selection | Pick best account-entitled stream and label it honestly | yt-dlp bestaudio URL; signed-out resolver and URL/expiry only | Extend | P0 | **unverified** — mocked format/expiry/auth cases and live yt-dlp resolution; never label YouTube lossless |
| Local library | Play the listener's own audio, including FLAC | No local-source provider | Extend | P1 | **unverified** — scan/tag/error fixtures, Unicode paths and real generated FLAC playback at all required rates |
| Subsonic / Navidrome | User-configured owned-library server source | No compatible-server provider | Extend | P1 | **unverified** — mock auth/catalog/pagination/original-stream errors plus playback against an explicitly configured server |
| Jellyfin | User-configured owned-library server source | No Jellyfin provider | Extend | P1 | **unverified** — mock server/auth/library/direct-stream tests and configured-server playback |
| Conservative cross-source matching | Match owned copies while preserving recording/version | No provider-neutral matching | Extend | P1 | **unverified** — wrong-version, ambiguous-artist, duplicate-title, duration and missing-metadata rejection tests |
| Lossless and Hi-Res source handling | Preserve actual owned-source quality up to 24-bit/192 kHz | No source-quality model or owned-source playback | Extend | P1 | **unverified** — generated 16/44.1, 24/96 and 24/192 FLAC decoded/playback tests; no conversion-based lossless claim |
| Output device picker | Enumerate/select output hardware and recover from removal | No mpv device picker | Port | P1 | **unverified** — real device-list parsing, selection/removal/recovery tests on each native OS |
| Exclusive/direct audio output | WASAPI/CoreAudio exclusive or direct ALSA hardware | No verified exclusive/direct-output policy | Extend | P1 | **unverified** — active backend/device and effective format evidence from native hardware for each OS |
| Bit-perfect processing policy | Disable all sample-altering processing when requested | Software volume/normalization exist without a bit-perfect guard | Extend | P1 | **unverified** — tests reject/invalidate EQ, normalization, resampling, speed/pitch and crossfade; native output proof required |
| Source/output telemetry | Show actual codec, bit depth, sample rate and bitrate | mpv model observes time/pause/duration, not full audio format | Extend | P1 | **unverified** — real mpv property capture against known fixtures; unknown values stay unknown |
| Parametric EQ and presets | Desktop has fixed ten-band EQ/presets; arbitrary frequency/Q bands are a CLI addition | No YouTube parametric-EQ commands | Extend | P1 | **unverified** — filter construction/range/persistence tests, known-tone response and live changes; disabled in bit-perfect mode |
| Loudness normalization | Desktop uses ReplayGain-style tags/fallback gain, not a loudness scan | mpv loudnorm command targeting -14 LUFS exists | Extend | P1 | **unverified** — retained filter/restart tests, fixture level measurements, explicit policy choice and bit-perfect conflict checks |
| Gapless | Continuous transitions where source/device permit | Prefetch/next append and weak mpv gapless strategy exist | Extend | P1 | **unverified** — local adjacent-fixture transition measurement and queue-change races; option presence alone insufficient |
| Crossfade | Configurable overlap between tracks | Existing crossfade belongs to service being removed | Port | P2 | **unverified** — new shared-player design and measured overlap tests; cannot reuse removed service implementation |
| Playback speed and pitch | User-adjustable speed/pitch controls | Not public YouTube player commands | Port | P2 | **unverified** — parameter bounds, reset, live fixture behavior and bit-perfect conflict tests |
| Sleep timer | Stop/pause playback after chosen time | No timer command/state | Port | P2 | **unverified** — controllable-clock expiry/cancel/restart tests and real timer playback check |
| Skip silence | Requested CLI option; no standalone implementation found in supplied Desktop source | Not exposed by current player | Extend | P2 | **unverified** — silence/tone fixture timing, processing telemetry and bit-perfect conflict test |
| Last.fm scrobbling | Listening submission and now-playing updates | No scrobbling implementation | Port | P2 | **unverified** — user's own API key, fake timing/dedup/auth/network tests and explicit own-account validation |
| Discord presence | Optional listening activity | No presence adapter | Port | P2 | **unverified** — opt-in IPC lifecycle/redaction tests and local Discord check |
| Local playlists | User-managed portable playlists | Service playlists only; no owned local-playlist store | Port | P2 | **unverified** — CRUD, stable source IDs, atomic persistence and missing-track handling tests |
| Listening statistics | Local listening history and aggregates | No statistics subsystem | Port | P2 | **unverified** — fake-clock duration/seek/repeat dedup tests and clear/export behavior |
| Lyrics romanization | Desktop displays supplied transliteration; general offline engine not established | No romanization layer | Extend | P2 | **unverified** — choose a tested engine or defer with reason; script/language fixtures and toggle preserving source lyric timing |
| Automix | Optional transition planning | No provider-neutral automix | Port | P2 | **unverified** — defer implementation until reliable gapless/crossfade/metadata contracts; later deterministic plans and measured audio transitions |
| Owned-source offline copies | Explicit downloads of user's entitled sources | Metadata/artwork caching only | Extend | P2 | **unverified** — provider capability/auth checks, interrupted-download integrity and local replay tests |
| Session and metadata cache | Restore context and provide fast startup | Versioned saved state and bounded-age catalog cache exist | Extend | P1 | **unverified** — corrupt/interrupted writes, account separation, existing-file replacement and restart tests on Windows/Unix |
| Native credentials | Protect sign-in data and never log secrets | macOS Keychain; private Unix files; Windows file ACL gap | Extend | P0 | **unverified** — storage migration/access-control and redacted diagnostics tests; validate native Windows storage |
| Windows IPC and crash cleanup | Full native Windows playback | Unix-only mpv transport and FIFO test block compilation | Extend | P0 | **unverified** — named-pipe roundtrip, failed startup/restart, forced-parent-kill and no-orphan tests |
| Windows browser/console support | Discover profiles and shut down cleanly | Linux paths/default-browser probes and inert shutdown fallback | Extend | P0 | **unverified** — profile fixtures, native login guidance, console Ctrl-C/close and terminal restoration checks |
| Linux platform | Build/run, MPRIS and direct output | Existing Linux implementation | Reuse | P0 | **unverified** — native CI build/tests under session D-Bus, terminal demo and real playback/device checks |
| macOS platform | Build/run, media keys and native output | Existing macOS run loop/media/power integration | Reuse | P1 | **unverified** — macOS CI plus native media/playback/exclusive-device checks; Windows result is insufficient |
| Doctor | Check tools, sources, account and audio devices | Tool/catalog/sign-in/stream probes exist | Extend | P0 | **unverified** — missing-tool/offline/expired-auth fixtures, real dependency versions and read-only source/audio probes |
| Safe distribution and updates | Install only LastWave artifacts | Inherited updater/install/workflow targets require replacement | Extend | P0 | **unverified** — disable inherited requests before branded runs; inspect install assets, checksums and clean-clone build |
| Dependency/fault/soak hardening | Reliable playback over long sessions and failures | Useful parser/player/UI faults exist; full requested soak absent | Extend | P1 | **unverified** — fmt, strict Clippy, workspace tests, release build, dependency checks, network/tool/process faults and one-hour local soak with CPU/memory/orphan data |
| Spotify / Connect / DJ | Outside this project's requested source set | Dedicated catalog/playback crates, features, UI and packaging | Drop | P0 | **unverified** — dependency-tree and tracked-file review prove removal; keep unrelated working tests |
| Arbitrary public lossless catalogs | Not an authorized owned-source provider | No supported implementation to adopt | Drop | P0 | **unverified** — source registry accepts only explicit supported providers; no shipped public catalog endpoint |

## Recording results

Replace a row's evidence entry only after execution, including the exact command, platform/tool versions, pass/failure result and evidence file or CI run. Use **tested with fakes only** for isolated/mock/harness results even when they pass; source/device end-to-end behavior remains unverified until run. A single row may record separate outcomes for tests and native playback.

Optional P2 features may be deferred with a specific technical reason and a follow-up verification plan, but must not be advertised as available. Required P0/P1 work remains open until its gate is met or the final report identifies a concrete blocker. Commit count does not substitute for functionality or evidence.

## Firebird Rust reuse update

The user supplied LastWave's Rust backend after the initial matrix was written.
[Firebird analysis](analysis/firebird.md) records revision, file references and
limitations. The table above continues to describe the terminal baseline; these
additional candidates change the implementation plan, not verification status.

| Feature group | Additional Rust evidence | Updated treatment / gate |
| --- | --- | --- |
| Local files and library | `storage/local_music_library.rs:99`, `local_audio_tags.rs:32`, SQLite playlists and tests | Port Rust scanning/tags/storage through source-neutral adapters; fix extension-based codec/bitrate guesses and run real FLAC fixtures |
| Lossless providers | `LosslessSourceBackend` contract; production uses `NoopLosslessBackend` in `commands/state.rs:234`; no Subsonic/Jellyfin implementation found | Implement owned-source adapters; do not advertise the no-op as a working catalog |
| PCM / bit-perfect policy | Pure model/negotiator and mockable WASAPI backend | Reuse policy/tests; add observed-source/output checks and native direct/exclusive verification |
| Device control | Real Windows COM/WASAPI probing code, but production controller is constructed with no-op playback sink; non-Windows exclusive path returns early | Extract Windows backend with explicit live wiring; independently implement CoreAudio/ALSA, prove changes reach real playback |
| EQ and ReplayGain | Ten fixed EQ bands, filter composition, headphone profiles and ReplayGain math in Rust | Port useful processing rules/tests, extend to arbitrary parametric bands; enforce bit-perfect conflicts |
| Rate/pitch/sleep | Rust service methods and fake playback infrastructure | Port through canonical player commands and timed tests; no duplicate queue/service owner |
| Crossfade / AutoMix | Dual-deck engine plus pure mix planners/guards/analysis | Reuse pure policies after reliable local playback; postpone native deck engine until lifetime/transition/soak evidence |
| Lyrics / playlists / stats / scrobbling / presence | Existing Rust repositories and services | Prefer small Rust extracts to Dart translation; remove Tauri/application-graph coupling, retain privacy and opt-in behavior |
| Native credentials | Keyring adapter with suppressed persistence errors and Desktop migration | Reuse native storage idea with explicit durable errors; isolate CLI namespace and never import Desktop sessions silently |
| Firebird build evidence | `cargo test -p firebird-models --locked` failed before model compile because `link.exe` was absent | **unverified** — initialize/install C++ build environment and rerun; fake tests still do not prove real audio |

No Firebird feature is marked verified from inspection. Its test suite contains
fake deck/controller tests, and its libmpv engine is an alternative in-process
audio transport rather than a subprocess IPC fix.

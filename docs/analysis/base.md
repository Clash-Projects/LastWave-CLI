# Terminal reference analysis

Analysis date: 2026-11-28. This is a source inspection, **unverified at runtime**. A build or a test passing is recorded separately in the baseline report; the existence of a test is not a passing result.

The local source archive declares version 0.5.3, Rust 1.90 and edition 2024. It contains seven workspace crates and an empty `vendor/` checkout for two dependencies. The archive has no `.git` directory, so the revision claimed in planning notes cannot be established from local Git metadata. A recursive clone pinned to a verified revision is needed for a reproducible baseline.

## Reference notation

The paths below use the planned `lastwave`/`lastwave-*` crate names as aliases for the corresponding binary and role-matched crates in the terminal reference. Line numbers refer to the inspected, unchanged reference archive, before renaming or edits. These are source pointers, not claims that those files already exist in this repository. A historical playback crate that handles only Spotify is described by role rather than assigned a Lastwave crate name.

## Workspace and dependencies

| Role | Current responsibility | Lastwave treatment |
| --- | --- | --- |
| `lastwave` | Clap commands, dependency checks, account login, headless play, TUI entry point, updates and Linux setup | Retain entry points; replace identity and distribution logic; remove Spotify-only commands |
| `lastwave-core` | Catalog and player models, config, paths, lyrics fallback, shared HTTP timeouts, release updater | Reuse models and IO with new source capabilities and explicit audio metadata |
| `lastwave-os` | macOS run loop, media keys and Keychain; Linux D-Bus/MPRIS, notifications, power events; fallback implementations elsewhere | Reuse Linux/macOS support; implement Windows integration and safe secret storage separately |
| `lastwave-ytmusic` | InnerTube catalog, cookie authentication, library, lyrics, queue, stream resolution and mpv process | Reuse; separate source resolution from player transport before adding owned sources |
| `lastwave-tui` | Ratatui app, background loader, service adapters, views, images, settings, demo and headless test harness | Retain app behavior/tests; redesign presentation and remove service-specific UI assumptions |
| Spotify catalog crate | Spotify session, Web API, catalog, library, Connect and DJ | Remove from Lastwave workspace |
| Spotify playback crate | lib-based Spotify playback and platform audio backend | Remove; the YouTube player is in `lastwave-ytmusic/src/player`, not this crate |

Dependency direction: binary → TUI + core + OS + selected services; TUI → core + OS + selected service adapters; YouTube service → core; core → OS. No catalog trait spans all providers: the UI backend uses feature-gated `Account`, `Catalog` and `Player` enums with a dispatch macro (`lastwave-tui/src/backend/mod.rs:43`, `:62`, `:172`, `:221`, `:448`). The service type is a two-variant enum and URI routing uses its scheme (`lastwave-core/src/service.rs:6`, `:15`). Extending providers therefore needs deliberate capability and URI changes, not only a new HTTP client.

The root manifest patches both the Spotify library family and `ratatui-image` to local submodules. Cargo resolves patches even for a YouTube-only binary, so an archive with empty submodule directories is insufficient. Removing Spotify also removes its playback crate and all library patches. Keep the image fix only with its license and a pinned, reproducible dependency, or verify whether the published image crate already contains it. A YouTube-only build does not link Spotify audio backends, but `cargo test --workspace` still includes every current workspace crate.

## Startup and event flow

`lastwave/src/main.rs:167` installs the TLS provider, parses Clap, resolves paths and loads credentials configuration. CLI commands route to login, logout, doctor, headless play, demo or update; no command enters the TUI. The OS owns the macOS main thread while Tokio runs application work (`lastwave-os/src/lib.rs:28`).

The TUI opens each configured account independently (`lastwave-tui/src/lib.rs:87`); a failed account does not block others. Terminal setup enables raw mode, alternate screen, mouse and focus reporting, installs a panic restoration hook and detects graphics (`:140`). Demo mode uses sample data and omits media controls, playback and session persistence (`:131`, `:191`).

The central loop (`lastwave-tui/src/lib.rs:262`) selects among input, shutdown, background app events and ticks. Input is biased first; bursts of input/data are drained before drawing, with an image-per-frame limit. Color polling, media state and notifications follow events. The `App` owns navigation and state; `Loader` owns asynchronous catalog/image work. Loader results carry view IDs and service identity, so delayed page responses can be rejected after navigation. Dropping `Fetch` aborts its task (`lastwave-tui/src/loader.rs:47`). Screens are drawn only when needed, while reduced motion/power settings control animation and ticker work.

## Catalog, search and authentication

`lastwave-ytmusic/src/lib.rs` exposes home, search, suggestions, artists, album/playlist info, paginated tracks, library actions, radio and lyrics. `pages.rs` retains continuation tokens while yielding pages; the public stream is Send and owns its client. Home chips and quick picks already exist. Catalog parsing uses recorded JSON fixtures instead of relying only on live responses.

InnerTube is an HTTP JSON client with `WEB_REMIX` for catalog and `ANDROID_MUSIC` for timed lyrics (`lastwave-ytmusic/src/innertube.rs:22`, `:38`). It tracks visitor identity, multi-account identity, cookie generations and session updates. Transient requests retry up to three attempts (`:29`, `:184`). Shared HTTP clients have a 5 s connect timeout and 15 s request timeout (`lastwave-core/src/http.rs:5`).

Signed-out catalog access is supported. Sign-in borrows a browser session using yt-dlp, retains YouTube cookies, asks which Google/brand account to use, and validates the candidate before replacing a saved session (`lastwave-ytmusic/src/auth.rs:199`). Refused library requests allow the saved browser session to be refreshed in a later request (`lastwave-ytmusic/src/lib.rs`, `checked`/`noting`). Cookies are secrets; fixtures and diagnostic logs need continued redaction review.

Credential storage can use a private file or the macOS Keychain (`lastwave-core/src/paths.rs:94`); Linux and Windows use an unavailable secret-store fallback unless files are selected. File creation sets Unix mode 0600 but does not configure a Windows DACL (`:160`). Existing file migration into Keychain is supported. This storage is not yet adequate evidence of Windows credential protection.

**Windows authentication gap:** all non-macOS builds currently use Linux browser profile locations and default-browser commands (`lastwave-ytmusic/src/auth.rs:89`, `:160`); profile discovery reads `HOME` (`:137`). Windows needs its own browser paths, default-browser detection and user-home handling. Chromium cookie locking/decryption failures must have a usable import alternative without logging cookie values.

## Player, queue and failure handling

The YouTube player is an actor: its public handle sends commands over an unbounded channel; one engine task owns mpv, queue, stream cache and request state (`lastwave-ytmusic/src/player/mod.rs:57`, `:248`, `:351`). Context loading and stream resolution run outside the actor. Context generation numbers reject stale loads, and mpv instance IDs reject messages from previous processes. Queue additions preserve request order even if metadata returns out of order.

Playback controls already cover play/resume, pause, next, previous, seek, volume, normalization, shuffle, repeat, queue clear/add and skip-to (`lastwave-ytmusic/src/player/mod.rs:62`). Previous restarts the current song after 3 s. The queue separates user additions, context and autoplay; user additions precede remaining context, then radio (`lastwave-ytmusic/src/player/queue.rs:30`, `:97`). It preserves history, handles duplicate context tracks and can append pages while shuffled. UI queue reports are bounded to 100 entries (`:13`, `:235`).

Next-song stream resolution and append are prepared while a song plays. mpv starts with playlist prefetch and weak gapless mode (`lastwave-ytmusic/src/player/mpv.rs:112`). The engine appends the next track near the end and handles race conditions when the queue changes. This is an existing gapless strategy, **not a verified guarantee** for every codec/device. Crossfade capability is currently limited to Spotify (`lastwave-tui/src/backend/mod.rs:165`); YouTube crossfade is not implemented.

The resolver invokes yt-dlp with `--no-config --no-playlist -f bestaudio/best -g` and a 40 s timeout (`lastwave-ytmusic/src/player/stream.rs:56`). It caches URLs until an expiry safety margin; expired URLs are refreshed. Bot checks are detected separately. Failed playback can retry with a fresh URL and mpv's own resolver, and stops after five consecutive skipped songs (`lastwave-ytmusic/src/player/mod.rs:49`). Seek acknowledgements time out after 10 s so display position cannot remain indefinitely blocked.

**Audio-quality gap:** stream resolution currently runs without cookies and stores only a URL and expiry (`lastwave-ytmusic/src/player/stream.rs:44`, `:55`). Catalog sign-in does not make stream selection account-aware. Metadata for codec, bit depth, source/output sample rates and bitrate is not present in this stream model. There is no owned-file/server provider, cross-source track matching, exclusive-output configuration, or bit-perfect verification. These need new contracts and real generated-audio tests. Lossy YouTube streams must retain accurate labels.

Normalization is a live mpv `loudnorm` filter targeting -14 LUFS (`lastwave-ytmusic/src/player/mod.rs:198`). Volume is software volume. No bit-perfect policy disables them. Parametric EQ, output-device selection, speed/pitch, silence skip and sleep timer are not public player commands in this implementation.

## IPC and process lifetime

`lastwave-ytmusic/src/player/mpv.rs:9` unconditionally imports Unix file descriptors and Unix sockets. Startup creates a socket pair, makes one FD inheritable in `pre_exec`, and passes `--input-ipc-client=fd://N` (`:80`, `:216`). Closing the connection makes mpv terminate, including after a process crash. Commands use request IDs and one-shot replies with a 5 s timeout; events share a JSON reader task (`:160`, `:225`). Startup inspects mpv version to select pre/post-0.38 `loadfile` arguments. Normal shutdown asks mpv to quit, then waits or kills it (`:195`); `kill_on_drop` is an additional safeguard.

Windows named pipes must sit behind an async transport boundary without changing actor semantics, correlation IDs or event parsing. Named-pipe connection loss alone is not proof that Windows mpv will exit: use a tested process supervisor/job mechanism and a parent-crash test. Current Unix IPC is a compile blocker, not simply an optional unsupported feature.

One player regression test uses `libc::mkfifo` without a Unix gate (`lastwave-ytmusic/src/player/mod.rs:1261`). Preserve the scenario's intent with a Windows equivalent rather than removing it to obtain a passing build. The real-terminal smoke test module is already Unix-gated (`lastwave/tests/smoke.rs:4`); Windows needs additional terminal start/input/cleanup coverage.

## UI, themes and artwork

Views include home, search, library, playlist/album, artist, queue, settings, help, command palette and now-playing lyrics. Mouse/keyboard controls, hover, menus, seek/volume dragging, media state and scroll behavior already have substantial app logic and tests. The current demo is based on Spotify URIs/metadata, even in a YouTube-only build; rebuilding the demo as Lastwave sample data is part of service removal, not a text substitution alone.

Graphics support automatic Kitty/Sixel/iTerm2 and half-block fallback (`lastwave-tui/src/graphics.rs:39`). Cover encoding/prefetch have separate semaphores; the loader avoids decoding offscreen images and prunes artwork unused for 60 days (`lastwave-tui/src/loader.rs:44`, `:228`). The vendored image patch releases uploaded Kitty image buffers; removing it without replacement needs memory verification.

The palette is mutable and shared through a lock (`lastwave-tui/src/theme.rs:77`). Accent extraction samples cover art, tunes contrast and fades over 600 ms (`:11`, `:169`, `:197`). Colors can follow terminal colors or a Linux desktop theme, and `theme.toml` overlays the selected palette with a one-second file poll (`lastwave-tui/src/colors.rs:71`, `:96`, `:139`). Custom theme reload already exists. Six named built-ins, theme browsing/preview and an original Lastwave layout do not yet exist.

## Persistence and caches

`lastwave-core/src/paths.rs:22` resolves config/data/cache roots through the OS path strategy. The app name, log name, secret namespace, Linux launcher/integration IDs and environment variables need coordinated replacement; new Lastwave data should not silently consume another application's credentials.

`lastwave-tui/src/state.rs` and `app/persist.rs` persist open view, selections, last track/context, position and volume. `datacache.rs:18` versions catalog cache envelopes, rejects data older than 30 days, and stores library/home/open-list data per service. Writes use a temporary file then rename (`:91`). This provides immediate cached UI followed by fresh data, **not offline audio**. Windows replacement behavior for existing destinations should be verified under interruption and concurrent launches.

Artwork is stored separately from catalog data; yt-dlp keeps its own resolver cache. No owned-source offline copy policy exists.

## Updates, distribution and identity

The updater has hard-coded original repository, user-agent, archive names, package-manager formulas and installer command (`lastwave-core/src/update.rs:18`, `:26`, `:89`, `:195`). Startup checks run by default; the TUI can download, replace and restart the binary. A once-per-usage star prompt opens the same repository (`lastwave-tui/src/ui/star.rs:22`, `app/mod.rs:2279`). Merely changing the binary name leaves these active.

Disable release installation and automatic update requests until Lastwave has its own verified release format. Rewrite installer/packaging/workflows and remove original links, assets, sponsorship prompts and website content before publication. Existing release targets cover Linux/macOS, not Windows. Preserve applicable copyright notices when importing code, independently of product branding. The local archive does not include a root license file despite declaring MIT; establish authoritative license material before shipping imported source.

## Tests and proof required

| Existing layer | Scope | Verification still required |
| --- | --- | --- |
| Parser/unit tests | Recorded catalog, home, library, cookies, lyrics; queue ordering and retries | Run unchanged baseline and rerun after migration |
| Headless UI harness (`lastwave-tui/src/harness.rs:40`) | Ratatui `TestBackend`; keys, clicks, resize, controllable clock; demo and fake catalog/player | Preserve fake playback and fault tests; replace service-specific demo fixtures carefully |
| Screen scenarios (`lastwave-tui/src/scenarios.rs:128`) | Saved text snapshots for major views | Inspect fresh Lastwave screens at 80×24 and 120×36 plus tiny terminals; never blindly bless diffs |
| mpv player tests (`lastwave-ytmusic/src/player/mod.rs:1143`) | Local generated tone playback, queue races, normalization, seek failure, player restart | Require mpv in CI so missing dependencies cannot silently bypass these checks |
| Unix terminal smoke tests (`lastwave/tests/smoke.rs:35`) | Real pseudo-terminal, input, signals and mode restoration | Execute on Linux/macOS; add equivalent Windows coverage |
| OS integration tests | Main-loop dispatch, MPRIS, notifications | Linux session D-Bus, native macOS and new Windows tests |
| Ignored online tests (`lastwave-ytmusic/tests/live.rs:17`) | Anonymous search, album, artist, radio, lyrics, home and suggestions | Run explicitly and report bot checks/network failures separately |
| Stream resolver online test | Actual yt-dlp URL resolution | Run on a suitable network with dependency versions recorded |

Dependency tests can return early without mpv/D-Bus; required-dependency environment flags make absence fatal in CI. The current CI matrix is Linux and macOS, includes feature permutations, formatting, Clippy, tests, Rust-version checks, packaging lint and dependency policy. Removing Spotify should simplify the workspace, not erase valid coverage. Current docs conflict on whether a JavaScript runtime is needed by the resolver: inspect actual yt-dlp behavior and record the observed version/result instead of repeating either claim.

## Migration order and review findings

1. Obtain a recursive pinned baseline; record OS/tool versions, untouched build, tests and demo behavior. Keep runtime failures visible.
2. Preserve reusable catalog/queue/TUI/OS logic and tests; remove Spotify catalog/playback/workspace patches and all Spotify-only flows. Adopt new IDs, paths, assets and fixtures. Disable original update traffic before running the branded binary.
3. Introduce transport/process interfaces and Windows IPC/auth/storage support while preserving Linux/macOS implementations. Gate platform-specific tests by capability and supply equivalent behavior tests where possible.
4. Build a provider-neutral source/quality contract around the existing queue and player actor; add owned-file/Subsonic/Jellyfin resolvers, conservative matching and explicit processing policy.
5. Implement and verify original themes/layout with the existing headless harness; expand audio, offline and failure tests before platform/release claims.

Source review completed against the referenced files after drafting this plan. Highest-risk assumptions corrected: the old playback crate is Spotify-only; Windows has auth, secret-protection and test gaps beyond IPC; catalog login does not authenticate stream selection; cached metadata is not offline audio; UI theme reload is already reusable; and tests that exist have not thereby been executed.

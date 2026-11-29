# LastWave CLI architecture

Design reviewed on 2026-11-28. This document describes the target, not a completed implementation. Product features are **unverified** until their commands and results are recorded in the baseline report and [parity matrix](PARITY.md).

## Product boundaries

LastWave CLI is a Rust terminal music client for YouTube Music and music the listener owns or is entitled to access through local files, a Subsonic-compatible server, or Jellyfin. YouTube remains a lossy source. FLAC and Hi-Res claims apply only when the actual selected source provides those formats; neither conversion nor upsampling improves a source's original quality.

Reuse the terminal reference's catalog parsers, queue behavior, player actor, asynchronous loader, image handling, headless harness and Linux/macOS integrations. Redesign its presentation and extend its boundaries incrementally after an unchanged baseline. Remove Spotify, its dedicated playback/catalog crates, library patches, Connect/DJ behavior, UI controls, credentials, packaging and examples. The old dedicated playback crate is Spotify-only; it is not the mpv engine to retain.

Source inspection and limitations are documented in [terminal analysis](analysis/base.md) and [desktop analysis](analysis/lastwave.md). File pointers in those documents refer to inspected references, not necessarily implemented LastWave files.

The supplied [Firebird Rust backend](analysis/firebird.md), inspected at `a5c8cf413869c8647c1cdf745c09ff6746cc396c`, adds already-written Rust models, local metadata/scanning, audio policies, DSP, transition planners, scrobbling and integrations. Prefer extracting tested Rust slices over translating equivalent Dart. Keep Tauri, desktop windows/tray, implicit Desktop credential migration and its application-wide state graph out of the CLI. Firebird's application currently injects an unconfigured lossless backend and a no-op output-controller sink; its source presence does not establish working lossless or exclusive output.

## Crate responsibilities

| Component | Retained responsibility | Planned extension |
| --- | --- | --- |
| `lastwave` | CLI commands, startup, logging, dependency checks, account management, headless playback and demo | Original command help, source/audio diagnostics and safe installation |
| `lastwave-core` | Catalog/player models, config, paths, HTTP policy and lyrics contracts | Provider identity, capabilities, owned-source identity, matching policy and explicit audio telemetry |
| `lastwave-ytmusic` | InnerTube catalog, browser-cookie sign-in, account/library actions, native `VISIONOS`/QuickJS (`.qbc`) stream resolution and `yt-dlp` (`quickjs-ng`) fallback | Authenticated format selection where supported; honest codec/bitrate metadata; provider adapter |
| `lastwave-tui` | App state, event loop, async loader, views, artwork, input, persistence and test harness | Original layout, theme selection/preview, source badges, device picker and quality details |
| `lastwave-os` | Native lifecycle, media controls, power/settings events and secret-store interfaces | Windows support and tested process supervision |
| New owned-source adapters | Not present in the reference | Local metadata/scanning, Subsonic-compatible API and Jellyfin API behind the same source contracts |
| Shared audio engine | Initially the retained mpv actor inside the YouTube service | Extract into `lastwave-audio` when owned sources are integrated; transport, playback, processing and telemetry stay provider-neutral |

Do not create parallel player implementations for every provider. Extract working mpv code with its tests once the baseline and renamed YouTube path are green. Domain types belong in core; the TUI must not depend on the details of HTTP endpoints or OS handles.

Firebird's native engine uses deferred-loaded in-process libmpv and has its own queue, dual-deck coordinator and FFI worker lifetime. Retain the terminal subprocess actor as the initial canonical playback engine; reuse Firebird's pure PCM/processing/matching/transition policies behind that boundary. An optional libmpv transport may be evaluated later through the same contract after native teardown/fixture/soak validation. Its Rust implementation does not replace Windows named-pipe process supervision by itself. Avoid two independent queue owners.

```mermaid
flowchart TD
    CLI[CLI commands] --> TUI[Terminal app and loader]
    CLI --> CORE[Core models and configuration]
    TUI --> PROVIDERS[Provider registry and capabilities]
    PROVIDERS --> YT[YouTube Music]
    PROVIDERS --> LOCAL[Local files]
    PROVIDERS --> SUB[Subsonic / Navidrome]
    PROVIDERS --> JF[Jellyfin]
    PROVIDERS --> AUDIO[Shared mpv actor]
    AUDIO --> IPC[Platform IPC and process supervisor]
    AUDIO --> REPORT[Observed audio telemetry]
    REPORT --> TUI
    TUI --> OS[Native integrations]
```

## Provider and track model

A provider instance has a stable local ID, type, display name and declared capabilities. Two servers using the same protocol remain distinct instances. Provider IDs and track IDs are namespaced; persistence and caches must never confuse equal item IDs from different servers.

Separate catalog operations from playback resolution. A catalog item describes a recording and its available actions. A resolved item provides an opaque local path or expiring URL, required request headers, source metadata and refresh instructions. URLs, authorization headers and cookies are ephemeral secrets, never durable track IDs or cache keys visible in logs. Lyrics, likes, library mutation, radio, seeking and downloads are capability checks, not assumptions made for every source.

Use the existing adapters as the migration point. Replace hard-coded service enum dispatch only as each new provider is integrated; preserve existing error handling and fake backends throughout. Paginated fetches support cancellation and bounded retention. Slow network results retain request-generation IDs so changing a page or skipping a song cannot apply stale work.

Owned-source adapters must use the user's configured servers and credentials. Do not ship an arbitrary third-party catalog or claim entitlement based on finding a matching title. Offline audio copies are allowed only for the user's configured owned sources and are explicit user actions; YouTube caches remain metadata/artwork/resolver caches.

## Conservative matching

First prefer an explicit provider item or a stable recording identifier validated against metadata. When searching the user's other sources, compare normalized title, all relevant artists, album, duration and version markers. Live, remix, remaster, instrumental, acoustic, explicit/clean and cover distinctions must not be silently removed. Duration alone and title alone are insufficient.

Return a ranked match explanation and reject ambiguous candidates. A low-confidence result falls back to the requested YouTube item or asks the listener to select a source. Once playback begins, never switch recordings or providers silently. Tests must include near-identical titles, multiple artists, alternate versions, duration boundaries and missing metadata.

## Queue and playback actor

Preserve the existing actor's single ownership of playback, queue and request state. User additions play before the remaining album/playlist context, followed by provider radio when supported. Shuffle preserves history; repeat modes and manual skips have explicit transitions. Track metadata loading, URL refresh and the next-item prefetch run outside the actor and return generation-tagged results.

The mpv process instance ID rejects events from old players. JSON commands retain request IDs, bounded response timeouts, pending-request cleanup and separate event parsing. Queue changes must invalidate an already prepared next track when necessary. The same state machine handles local files and server URLs; provider failure must not corrupt queue order.

Keep processing policy separate from mpv command strings. Changes to EQ, normalization, volume, speed, pitch, silence skipping and crossfade go through validated settings and report the effective state. Gapless operation is measured with fixtures and device-specific limitations; enabling an mpv option alone is not proof of seamless audio.

## Audio quality and bit-perfect policy

Maintain three distinct records: requested settings, observed source format and observed output format. Report codec, sample rate, channels, bitrate and bit depth when mpv provides them. Unknown values remain unknown; container names or file extensions are not measurements. A lossy source can still be high bitrate, but cannot become lossless through decoding to PCM.

Bit-perfect mode is an explicit processing policy plus verified output conditions:

- Request WASAPI exclusive output on Windows, exclusive CoreAudio where supported on macOS, or a chosen direct ALSA hardware device on Linux.
- Disable EQ, loudness normalization, software-volume scaling, speed/pitch processing, crossfade and other sample-altering filters. Do not force a different sample rate or bit depth.
- Observe the active audio driver/device, exclusive/direct status where available, source/output parameters, effective filters and volume after playback starts and after every reconfiguration.
- Display **bit-perfect** only when the source is suitable, the reported source/output formats match, the direct/exclusive output requirements are established and processing is inactive. Equality of sample rates alone is insufficient. Where the platform or mpv cannot establish a condition, display the requested mode with verification unavailable.

Switching to a shared device, enabling a processing option, encountering unsupported source parameters or losing telemetry invalidates the verification state immediately. A device picker exposes stable device IDs with readable names and recovers from device removal. Tests exercise the policy using generated 16-bit/44.1 kHz, 24-bit/96 kHz and 24-bit/192 kHz FLAC files. Physical output verification remains platform/device dependent and must be reported separately from decoded-file tests.

Extract Firebird's portable format negotiator and blocking-reason tests as a starting policy, then correct the distinction between requested and observed formats. Its current Windows configuration path writes requested format into a snapshot before reading output properties, and its non-Windows exclusive configuration returns early. The CLI must independently implement and verify CoreAudio/ALSA output and real production wiring; mock-injected controller tests do not prove that the live controller drives playback. Source-extension and quality-tier guesses remain unavailable telemetry, never verified format data.

## Platforms and process lifetime

Preserve the Unix inherited socketpair transport: mpv exits when the parent connection closes. Windows uses a separately implemented named-pipe transport behind the same async read/write boundary. It must have unique names, bounded connection retries, startup errors, no helper-console flashes and tested cleanup.

Attach Windows mpv to a Job Object configured to terminate children when its handle closes, checking every creation/configuration/assignment error. Normal Rust drop handling alone cannot prove crash cleanup. Keep transport selection out of queue and catalog code. A forced-parent-termination test checks for orphaned mpv processes; Unix gets an equivalent regression check.

Windows also needs browser discovery using native profile locations, user-home resolution, console shutdown handling and protected credential storage. Linux keeps MPRIS/D-Bus and native power behavior; macOS keeps main-thread run-loop and media integration. A successful cross-compile does not establish native playback, media keys or exclusive output.

## Original interface and themes

Retain navigation, mouse behavior, command palette and accessibility foundations while replacing layout, wordmark, screen hierarchy, now-playing presentation, player bar, icons, motion and empty/error states. At 80×24 prioritize the current context and playback controls; larger terminals can show the library rail and richer artwork/lyrics. Tiny terminals render a usable minimum-size message without panicking.

Provide at least six named built-in themes including pure black and a light palette, using shared semantic colors rather than hard-coded view colors. Reuse cover-accent extraction and TOML theme reload. Settings support live preview with an explicit save/revert boundary; invalid files preserve the last valid palette and show a useful error. Check text contrast, no-Nerd-Font labels, truecolor and limited-color/image fallbacks. Reduced motion disables animation and color transitions that are unnecessary for operation.

Review text screenshots of home, search, library, playlist/album, artist, queue, settings, command palette, now playing and failure/empty states at compact and large sizes. Preserve meaningful scenario assertions rather than accepting snapshots automatically.

## Persistence, credentials and distribution

Use new Lastwave config/data/cache namespaces; do not import another app's credentials implicitly. Config and saved sessions have versioned schemas, validated input, atomic replacement where supported and recovery from malformed/interrupted writes. Metadata/artwork caches are bounded by size/age and scoped to the provider and account. Never persist expired playback URLs as authoritative source metadata.

Secrets belong in protected native storage when available or explicitly selected private files. Diagnostics redact cookies, tokens, authorization headers and URL query credentials. Provider health checks must use read-only operations by default. Keep dependency diagnostics separate from network/account checks so offline users receive actionable results.

Disable automatic update requests, binary replacement and inherited release links until LastWave has its own tested release artifacts and integrity checks. Install scripts, package metadata and CI point only at this project. Preserve applicable third-party copyright and license notices independently of product branding.

## Implementation and evidence gates

1. Record untouched baseline versions, recursive revision, build, tests and demo; preserve failures.
2. Complete source analysis and review this design/parity plan against source.
3. Import/rebrand reusable code, remove Spotify and disable inherited distribution traffic. Build and run retained tests before adding new features.
4. Implement original UI/themes and test every core YouTube flow with both fakes and live services where possible.
5. Extract provider-neutral playback, implement owned sources and audio telemetry, then verify processing/exclusive-output behavior.
6. Add the prioritized desktop features and complete native platform work without weakening existing regressions.
7. Run formatting, Clippy, workspace tests, release build, dependency checks, fault scenarios, a one-hour local playback soak and independent review.

Each parity row records one of **verified**, **tested with fakes only**, or **unverified**, with a command/result or a concrete blocker. CI results count only after the corresponding run finishes. Linux and macOS remain unverified while only a Windows host has been exercised. No release or README may infer working audio from a passing compile or demo.

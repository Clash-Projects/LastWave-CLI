# Firebird Rust backend assessment

Inspected `Clash-Projects/firebird` at
`a5c8cf413869c8647c1cdf745c09ff6746cc396c` on 2026-11-28. This is the supplied
LastWave Rust backend, separate from the Flutter reference. All paths below are
relative to Firebird. Runtime/audio claims remain **unverified**.

## Structure and reuse boundary

The workspace has a pure `firebird-models` crate and a Tauri desktop package
(`Cargo.toml:1`, `src-tauri/Cargo.toml:1`). The model crate needs only serde,
chrono, regex, JSON, and Unicode normalization. It already describes PCM formats,
output-path reasons, DAC capabilities, track/stream/player snapshots, EQ,
matching vocabulary, lyrics, and artist credits (`crates/firebird-models/src/lib.rs`).

The backend contains real Rust implementations of local scanning/tags, SQLite,
keyring storage, InnerTube/QuickJS extraction, dual-deck libmpv, WASAPI probing,
SMTC/MPRIS, EQ/ReplayGain, AutoMix, lyrics, scrobbling, presence, and stats.
This is useful source, not a drop-in terminal library. `src-tauri/src/lib.rs`
boots windows/tray/Tauri IPC; `commands/state.rs:45` constructs the entire service
graph; most backend modules share Desktop preferences/database/models directly.
Audio itself calls `tauri::async_runtime::spawn` (`audio/playback_service.rs:1328`).
The WebView login and proof-token host depend on Tauri windows
(`extractor/yt_web_login.rs:10`, `ephemeral_webview_broker.rs:12`).

**Blend:** retain the proven terminal app/navigation/queue and subprocess mpv
transport initially. Reuse Firebird's pure audio policies/models, matching and
local metadata logic in focused modules with regression tests. Remove desktop
runtime, window, tray, unrelated services, and implicit migration behavior from
the extracted slice. Do not import Tauri into a CLI to obtain these policies.

## Audio engine and lifetime

`audio/playback_service.rs:223-923` implements an injected `MpvDeck` boundary and a
deferred-loaded C ABI implementation. Platform names include `libmpv-2.dll` /
`mpv-2.dll`, `libmpv.2.dylib`, and `libmpv.so.2` (`:396-441`). Its event worker
observes playback/time/audio properties; disposal wakes and joins the worker,
then calls `mpv_terminate_destroy` (`:898-921`). Playback uses primary and standby
decks with generation checks, queue/session management, retries, DSP, and timed
mixing. `shutdown_sync` stops both decks on normal application exit (`:4434-4457`).

This engine plays inside the process: it does not solve subprocess named-pipe
IPC and cannot orphan an external mpv child. Conversely native decoder faults
can crash the host process. The existing terminal subprocess engine provides a
different isolation boundary. Keep one canonical queue/actor; do not run two
competing queue state machines. A later optional libmpv engine would need the
same provider-neutral playback contract, audited FFI/event-worker teardown, and
native fixture/soak evidence before becoming the default.

## Lossless is a contract, not a bundled catalog

`audio/playback_service.rs:68-110` defines `LosslessSourceBackend` and a
`NoopLosslessBackend` that is unconfigured and returns `None`.
`commands/state.rs:232-240` actually injects the no-op backend. Thus this snapshot
does not wire an external lossless catalog into the application. No Subsonic,
Navidrome, or Jellyfin implementation was found in `src-tauri/src` or models.

Local owned-file code is directly useful:
`storage/local_music_library.rs:99-250` scans selected folders and updates a
local-songs playlist; `storage/local_audio_tags.rs:32-95` uses metadata parsing,
with ID3/FLAC/MP4 helpers and tests. Playback recognizes explicit local paths
before remote resolution (`audio/playback_service.rs:4648`). However its local
stream labels still guess format/bitrate from extensions: WAV is labeled FLAC,
and lossless gets a fixed 1411 kbps (`:4655-4676`). Do not copy those guesses into
CLI audio-quality reporting. Establish source format through an actual probe.

**CLI plan:** implement user-configured local/Subsonic/Jellyfin providers behind
an explicit source abstraction. Port scanner/tagging ideas and tests, not a
no-op catalog or a broad desktop download stack. Any offline copies must be
explicitly limited to the listener's owned/authorized sources.

## Exclusive output and telemetry gaps

`audio/wasapi_engine.rs:29-53` has an injectable backend and native Windows COM
endpoint/capability/hardware-volume work. Non-Windows operations are deliberately
unsupported. `audio/format_negotiator.rs:6-215` contains portable pure logic:
exact PCM matching, honest resampling/conversion fallbacks, and rejection of
bit-perfect claims while EQ/DSP/loudness/mixing/rate/pitch/software volume apply.
These policies and fixtures are the best early extraction candidates.

Two wiring limitations prevent treating the Desktop UI as proof:

- `commands/state.rs:231` constructs `AudioOutputController::new`, whose default
  is `NoopPlaybackSink` (`audio/output_controller.rs:81-116`, `:153-159`). The
  inspected startup wiring (`lib.rs:200-312`) connects EQ and SMTC but does not
  replace that sink with the real playback adapter or attach the controller.
  Commands in `commands/player.rs:364-413` call this controller. Policy tests
  inject backends, so they do not verify production graph wiring.
- `audio/playback_service.rs:3758-3766` returns early on non-Windows targets in
  `configure_wasapi`. Later CoreAudio/ALSA selection text is therefore not
  evidence that exclusive output works on those platforms.

`configure_wasapi` clears filters/ReplayGain and requests exclusive output, but
some property errors are ignored (`:3823-3859`). It also temporarily assigns the
requested format into the snapshot (`:3865-3870`) before refreshing actual
`audio-out-params` (`:4133`). A CLI badge must depend only on observed, current
telemetry and confirmed direct/exclusive conditions. Requested format is not
observed output; successful property writes alone are not physical audio proof.

## Processing, transitions, and services

Actual EQ is ten fixed bands, as `crates/firebird-models/src/equalizer_models.rs:10`
shows; the architecture document's fifteen-band wording is stale.
`audio/equalizer_controller.rs:196-231` builds a headroom-shifted filter chain and
optional crystalizer; it is not arbitrary frequency/Q parametric EQ.
`audio/loudness.rs` ports ReplayGain/fallback math, not a loudness scan.
Rate/pitch and sleep timer already have Rust methods
(`audio/playback_service.rs:4263-4366`). There is no standalone skip-silence
implementation in the inspected Rust modules.

Pure `audio/mix_planner.rs`, `dj_mix_planner.rs`, `mix_guard.rs`, and
`audio_analysis.rs` are candidates for tested reuse after reliable basic
playback. `automix_analyzer.rs` and the dual-deck coordinator add native-resource,
timing, and caching complexity; preserve failure budgets/finite-value guards and
measure transitions with local fixtures before enabling them. Prefetch or planner
unit tests alone cannot establish gapless audio or stable live mixing.

Rust implementations of lyrics racing/cache, scrobbler state/timing, listening
stats, local playlists, Discord IPC, and native media controls reduce the need
to translate Dart. Extract each through a small dependency boundary. Keep
scrobbles/presence opt-in, use the listener's own keys, and remove Desktop update
and unrelated service behavior. `storage/secure_store.rs:153-189` attempts native
keyring access but suppresses write errors and also caches in memory; extracted
CLI storage must distinguish durable success from session-only storage. Never
silently load Desktop credentials/databases through its legacy migration route.

## Tests, build, and provenance

Source grep found 201 `#[test]`/`#[tokio::test]` attributes in 95 Rust files.
`audio/playback_service.rs:6633` has an injected fake deck/factory; queue/session,
processing, and reorder/shuffle tests beginning at `:6827` use those fakes.
`output_controller.rs:973` likewise injects mocks. These are useful regressions,
not real-device runs. `scripts/check.ps1` runs workspace check and library tests;
its PowerShell error preference alone does not validate every native exit code.
The full backend also brings Tauri/native WebView dependencies and QuickJS C
compilation, while models should build independently of those platform SDKs.

Executed on the local Windows host:

```text
cargo test -p firebird-models --locked
exit 1: linker `link.exe` not found
```

The command downloaded dependencies and failed while compiling proc-macro build
scripts before models/tests could run. Status: **unverified**, blocked by the
MSVC build-tool environment. Retry with the discovered C++ toolchain initialized;
do not alter tests or change target silently to manufacture a pass. No libmpv
playback, device test, or Firebird workspace build was run in this review.

No LICENSE/COPYING file or Cargo package license field was found at the inspected
revision. The user identifies Firebird as their own LastWave backend and requests
reuse; retain this provenance and any third-party notices when extracting code.
Do not describe this reference as MIT-licensed merely because the new CLI has
chosen that license. No source was copied by this analysis.

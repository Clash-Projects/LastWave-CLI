# LastWave Desktop behavior and porting notes

Reviewed the supplied Desktop source snapshot on 2026-11-28. Paths and line
numbers below are relative to the Desktop repository, not the Rust workspace.
This is a code review: **runtime behavior is unverified** here. Test names identify
existing evidence to translate into Rust; they do not imply those tests were run.

## Search, identity, and matching

`lib/features/search/search_repository.dart:72` uses InnerTube for catalog search.
Its session memo shares in-flight work, keeps up to 80 query results for ten
minutes, and evicts errors/empty results so retry remains useful (`:86-109`).
Search covers songs, artists, albums, and playlists (`:192`); suggestions combine
catalog results with local recent searches (`:113`). The Last.fm constructor
argument is unused; it is not a second playback catalog.

Track identity is deliberately richer than a display title. The InnerTube matcher
at `lib/features/innertube/innertube_api.dart:4412-4952` accounts for featured
artists, versions, and title normalization before choosing a video. Album matching
at `lib/features/innertube/album_match.dart:22-95` rewards exact title/artist,
penalizes unexpected versions and commentary/karaoke/tribute/cover editions, and
can require a credited artist. Its default score also permits substring title
matches; do not reuse it unchanged as a lossless recording identity test.

The external lossless matcher at `lib/features/addons/addon_api.dart:669-851`
requires a title Dice score of at least 90 (or stripped-exact equality), compatible
artist credits, and duration within eight seconds when both durations are known.
It ranks version fidelity, duration, and album. Additional gates reject unexpected
remix/instrumental/karaoke/speed variants, unrelated feature credits, and ambiguous
language pools (`:353-668`, `:862-992`). Search begins with one query and only fans
out on a miss (`:1615-1756`). Tests in `test/addon_api_test.dart:347-898` cover
wrong artists, durations, duets, remixes, bilingual titles, and version noise.

**CLI plan:** port the identity policy as pure Rust functions, with separate
acceptance and ranking. Reject uncertain recordings rather than silently choosing
one. Carry source IDs, album, duration, edition, and full artist credits through
queue and cache keys. Add adversarial tests before enabling source substitution.

## Playback resolution and quality

`lib/features/player/playback_service.dart:2779-3077` resolves an explicit local
path/download first, then a configured preferred external source, then YouTube.
The current implementation awaits the preferred source before fallback; the
class's introductory mention of a source race is not the complete current flow.
Source resolution is deduplicated and cached, and generation checks reject stale
answers after rapid skipping (`:2800`, `:2968-2998`). Neighbor prefetch runs on a
serialized chain (`:3186-3269`). Errors retry the same tier, then YouTube, then skip
an unavailable item (`:3541-3649`).

YouTube resolution at `lib/features/innertube/innertube_api.dart:5014-5598` uses
client fallbacks, signed URL expiry, and stream caching. Candidate sorting prefers
audio-only, non-HLS, adaptive audio, then highest bitrate (or smallest when data
saver is selected) (`:5580-5594`). The YouTube tier is lossy; nothing in that path
makes it lossless. Playback failure invalidation is at `:5895-5905`; stale URLs
must be refreshed rather than persisted indefinitely.

### What Desktop's lossless feature actually provides

`lib/features/lossless/lossless_source.dart:3-24` declares a configured-source
contract. Its comment explicitly states that user addon URLs are the only
lossless catalog after the old built-in backend was removed. `AddonApi` implements
that contract; `lib/features/addons/addon_api.dart:79-238` parses user-configured
roots and calls manifest/search/stream endpoints. Tokenized servers may require
timestamped request signing. The implementation supports direct media URLs and
manifest assembly through a local server (`:1184-1446`). A configured addon URL
is a transport choice, not proof that the user has rights to its catalog.

The independent owned-file route is already real code:
`lib/features/library/local_music_library.dart:78-136` scans selected folders
without following links, reads tags/embedded covers, and maintains a local-songs
playlist. It never uploads that playlist to YouTube. Tags cover ID3, FLAC Vorbis
comments, and MP4 (`lib/features/library/local_audio_tags.dart:22`, `:156`, `:225`).
No Subsonic/Navidrome or Jellyfin adapter was found in the supplied `lib`/`test`.

**CLI plan:** implement explicit local, Subsonic-compatible, and Jellyfin adapters
for the user's own libraries. Preserve the source contract and fallback behavior,
but avoid a bundled external catalog or embedded addon signing secret. Downloads
are restricted to these owned/authorized sources. Probe actual codecs/rates;
quality labels and filenames are insufficient evidence.

Two Desktop shortcuts must not become CLI quality claims:

- `playback_service.dart:2942-2954` infers lossless from `.flac`/`.wav`, gives a
  fixed bitrate, and labels either extension `FLAC`. This is metadata fallback,
  not an audio probe; WAV is not itself a FLAC codec.
- `addon_api.dart:1255-1276` supplies missing bit depth/sample rate from requested
  quality defaults. The CLI should display unknown until a decoded stream or
  trusted probe reports those values.

## Queue, radio, shuffle, and persistence

The immutable UI snapshot includes queue/index, play/buffer position, repeat,
shuffle, rate/pitch, quality, output format, errors, and sleep timer
(`lib/features/player/player_state.dart:6-57`). Queue operations cover replace,
play-next, enqueue, remove, and reorder (`playback_service.dart:1972-2144`).
Shuffle order checks indices after queue edits; unavailable tracks are skipped;
repeat-one rearms the listen window and repeat-all wraps to a playable item
(`:3733-3838`).

Endless radio refills when six or fewer items remain, remembers seed IDs, and
appends at most ten fresh tracks (`:3844-3903`). Desktop can optionally try another
recommendation service; the CLI's YouTube-only product should retain only the
YouTube related-song branch. Queue deduplication considers title/primary artist
as well as video identity (`:3906-3954`). Session persistence saves a bounded
window (up to 200 entries around the current track) and restores paused
(`:4258-4310`).

**CLI plan:** keep catalog queue behavior, make source provenance explicit, and
test rapid skipping, late responses, queue edits under shuffle, repeat boundaries,
refill duplicates, huge queues, and crash restoration. Side effects belong outside
the queue reducer so deterministic tests can cover these races.

## Audio path, exclusive output, and bit-perfect status

Desktop's device API is Windows-specific:
`lib/features/audio_output/wasapi_engine.dart:11-55` uses Flutter method channels
to enumerate/probe WASAPI endpoints and hardware volume; `isSupported` is false
off Windows. Rendering remains in libmpv. The code is a useful policy reference,
not an implemented ALSA/CoreAudio device picker.

`format_negotiator.dart:12-117` first seeks exact source PCM rate/depth/channels.
Its fallback decisions explicitly mark resampling or conversion. The evaluator
at `:120-153` blocks a bit-perfect claim for unavailable device, EQ, normalization,
AutoMix, DSP, crossfade, non-unity rate/pitch, shared/non-active exclusive mode,
unknown output, conversion, resampling, or software volume. Exclusive requested
and exclusive applied are separate states.

`output_controller.dart:175-214` drops exclusive output while processing is on.
`playback_service.dart:2300-2335` uses weak gapless mode in exclusive output,
clears filters/ReplayGain/downmix normalization, and locks software volume to
100 when required. Actual `audio-out-params` are read at `:2563-2589`.
`output_controller.dart:392-488` compares live output against source PCM, rejects
float output and mismatches, and publishes reasons instead of an unconditional
badge. However, the source side may still originate in inferred stream metadata;
the CLI must close that telemetry gap.

**CLI plan:** model policy independently from transport. Use WASAPI exclusive,
CoreAudio exclusive, or explicit ALSA hardware output; verify each on its host.
Read source and output codec/PCM/rate/depth/channels from mpv. Report unsupported
or unknown honestly and never upsample to create a Hi-Res label. Preserve safe
volume behavior when leaving exclusive mode. `test/audio_output_test.dart:31-390`
and `test/phase3_audio_test.dart:63` are templates for pure policy tests, not proof
of a physical DAC path.

## EQ, loudness, speed, transitions, and sleep

Desktop EQ is fixed ten-band gain control with presets, headphone correction,
and optional transient sharpening, rather than a full arbitrary parametric EQ
(`lib/features/equalizer/equalizer_models.dart:25-155`,
`equalizer_controller.dart:139-172`). Filters are merged into one lavfi graph
(`lib/features/player/audio_graph.dart:1`), applied with 50 ms debounce
(`playback_service.dart:2372-2383`), and gated against bit-perfect output. CLI
parametric bands need their own frequency/Q/gain model and validation.

`lib/features/player/loudness.dart:3-25` is ReplayGain-style correction toward
about -14 LUFS: +4 dB preamp on tagged -18 LUFS reference and a conservative -3 dB
fallback without tags. It explicitly does **not** measure loudness. Album mode
uses album tags when consistent and peak-aware attenuation (`:45-110`);
`playback_service.dart:2484` maps policy to mpv. Do not claim a loudness scan.

Speed and independent pitch are composed with `scaletempo` and mpv rate controls
(`playback_service.dart:2408-2477`). Crossfade/AutoMix uses a standby deck;
`lib/features/player/mix_planner.dart:53-103` preserves consecutive album tracks,
live recordings, spoken word, and very short tracks as gapless transitions.
The sleep timer pauses at the deadline (`playback_service.dart:2701-2729`). No
standalone skip-silence implementation was found in `lib`.

**CLI priorities:** implement parametric EQ and ReplayGain first with bit-perfect
exclusion tests; then speed/pitch and sleep; then real dual-deck transitions.
Do not describe stream prefetch alone as verified gapless playback.

## AutoMix

`lib/features/automix/automix_analyzer.dart:13-100` decodes up to 60 seconds of
head/tail into 11025 Hz PCM using a hidden mpv output, serializes background jobs,
keys results by actual stream identity, and caches analyses. It has deadlines,
crash markers, and session shutdown after repeated decode failures (`:140-374`).
The pure planner at `dj_mix_planner.dart:78-214` uses beat confidence, 8/16-bar
requests, bounded ±8% retiming, and blend limits; insufficient evidence yields a
filter blend or fallback rather than forced beat matching. `mix_guard.dart:11`
tracks deck readings/fault budgets for repair. These are substantial state and
native-resource concerns; port after basic playback and soak tests, with analysis
on owned fixtures and separate finite-value/tempo/window tests. Existing suites:
`test/automix_planner_test.dart`, `automix_robustness_test.dart`,
`automix_beat_test.dart`, and `automix_service_live_test.dart`.

## Lyrics, library, presence, and scrobbling

Lyrics have line/word timing and optional supplied transliteration
(`lib/features/lyrics/lyrics_models.dart:27-35`). The repository uses bounded
memory plus disk snapshots, shares in-flight requests, gives a preferred provider
a four-second head start, then races providers under a twelve-second budget
(`lyrics_repository.dart:331-469`, `:624-740`). It can show line-synced partial
results while seeking word timing. Duration plausibility and version matching
matter more than the earliest response. Translation uses a public translation
endpoint with per-track/language caching (`lyrics_translation.dart:34-91`).
Supplied transliteration storage/display is implemented; the inspected code does
not establish a general offline romanization engine. Keep romanization separately
specified and defer it if no tested engine is available.

Local playlists persist rich track identity, custom covers, pinned state, and
liked songs (`lib/features/library/playlists.dart:128-438`). YouTube library sync
is an account-scoped reconciliation flow with paced writes and missing-ID
resolution (`yt_library_sync.dart:238`, `:356-551`, `:575-893`). CLI reads can be
reused first; edits/sync need account-switch and offline/conflict tests.

Scrobbles use the listener's own Last.fm key/secret/session
(`lib/features/lastfm/scrobble_repository.dart:34-39`), paced signed writes, and
an in-memory queue capped at 200 (`:65-71`, `:179-204`). Listening time is
accumulated separately from seek position. Desktop's configurable percentage
threshold is clamped to 30–240 seconds (`playback_service.dart:4156-4178`);
YouTube history has a separate 20-second trigger (`:4142-4153`). Do not treat that
Desktop threshold as a substitute for verifying a scrobbling provider's rules.
Extra backends are optional (`lib/features/scrobblers/extra_scrobblers.dart:42`).
Listening stats derive local plays and cached artwork
(`lib/features/stats/stats_providers.dart:209-243`), so guest usage can retain
history without sending external data.

Discord presence uses local IPC, 15-second throttling, reconnection, and a short
grace period before clearing inactive playback
(`lib/features/presence/discord_presence_service.dart:10-65`). Linux media control
and Windows SMTC are separate integration files (`mpris/mpris_service.dart`,
`smtc/smtc_service.dart`). Keep these optional and independently verified.

## Verification and port order

1. Preserve working catalog navigation/playback; test queue and cancellation.
2. Add owned local-file playback and real media telemetry, then generated FLAC
   fixtures at 16/44.1, 24/96, and 24/192. Add authenticated mock Subsonic/Jellyfin
   servers, expiry, errors, and matching adversaries.
3. Add platform-specific exclusive policy and observed format checks. Hardware
   path validation remains unverified on hosts not actually run.
4. Add EQ/ReplayGain/speed/sleep with conflicts tested against exclusive output.
5. Add local playlists, durable listening stats/scrobble retries, presence, and
   lyric upgrades. Keep optional remote services opt-in.
6. Add dual-deck transitions and AutoMix only after process cleanup, memory, and
   continuous local-playback soak tests pass.

Inspection commands used `rg --files lib/features test`, targeted `rg -n`, and
line-numbered reads of the referenced Dart files. Result: the listed behaviors
and tests are present in source. Desktop tests/build/live playback were **not
run** as part of this analysis. Some live suites have host/flag gates, e.g.
`test/playback_service_live_test.dart:143` requires Windows and `LIVE_PLAYBACK`;
`automix_service_live_test.dart:194` requires native mpv. A pure policy test pass
would not establish real streaming, exclusive audio, gapless output, or soak
stability.

# Audio focus and playback audit

Reviewed against the desktop playback architecture on 2026-12-10. LastWave-CLI has no Android
AudioFocusRequest or Media3 stack: `lastwave-audio::Mpv` is the shared playback transport, and the
TUI, `lastwave play`, and owned-source commands are its clients.

## Existing interruption paths

| Path | File and function | Finding | Result |
| --- | --- | --- | --- |
| TUI suspend | `crates/lastwave-tui/src/app/mod.rs::on_power` | Pauses the active player on sleep and reconnects after a long sleep. | Kept; the player now preserves an explicit pause while a track is loading. |
| Headless YouTube suspend | `crates/lastwave/src/ytmusic/playback.rs::play` | Previously did not subscribe to power events. | Added the shared OS power watcher and idempotent pause. |
| Owned-source suspend | `crates/lastwave/src/owned.rs::playback` | Previously bypassed system media and power integration. | Added media state/commands and sleep pause. Wake does not auto-resume a stream whose device state was not verified. |
| Linux media controls | `crates/lastwave-os/src/linux/media.rs` | MPRIS commands are explicit user/system commands, not notification interruption hacks. | Kept. |
| macOS media controls | `crates/lastwave-os/src/macos/media.rs` | Remote commands are explicit controls. | Kept. |
| Sleep coordination | `crates/lastwave-os/src/linux/power.rs`, `macos/power.rs` | Uses native logind/IOKit suspend notifications and a short grace period. | Kept. |
| Output changes | `crates/lastwave-os/src/macos/audio.rs` | A CoreAudio default-output watcher exists but is not consumed. | No separate pause workaround added: mpv's WASAPI/CoreAudio backends own device hotplug. |
| Windows OS layer | `crates/lastwave-os/src/windows` | No media/power/audio implementation yet; fallback controls are unavailable. | Documented limitation; no fake focus implementation added. |

No notification receiver, polling loop, or system-volume mutation was found. Linux sets the
PulseAudio media role to `music` at process startup; it does not force pauses or ducking. mpv is
started with one supervised IPC actor per player, and its output backends handle device changes.

## State ownership changes

`lastwave-ytmusic::player::Engine` remains the sole owner of the queue, mpv, and playback intent.
`SetPaused(bool)` replaces the old fire-and-forget pause command. It records pause intent while a
context or stream URL is loading, applies it when mpv is loaded, and filters stale mpv `pause`
property events. `Player::unpause` and the TUI backend wrappers make Play idempotent instead of
toggling against delayed state.

Headless Now Playing state now keeps a monotonic position anchor. Volume, artwork, and sparse
position events no longer reset the system controls to an old position. Owned-source playback
publishes the same `State` shape and handles media commands through its mpv actor.

## Desktop mapping of the requested focus policy

Desktop audio servers and mpv own notification ducking and device handoff. LastWave sends no
manual volume changes for unrelated system sounds. Explicit Pause/Play commands and native sleep
events update the shared playback state. A transient OS focus callback equivalent is not exposed
by the current cross-platform OS crate; adding a platform-specific duck/pause policy without a
real callback would be a workaround, so it remains out of scope.

## Verification

Static review covered all playback, service, media, power, and audio-routing files in the CLI
workspace. `git diff --check` passes. Builds, unit tests, hardware output, suspend/wake, and
physical device hotplug were not run in this continuation, per the saved session instruction.

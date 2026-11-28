# Audio controls

YouTube Music uses the terminal queue and player. Owned music currently uses command-line playback; both use the shared mpv transport. Put mpv on PATH before running these commands.

```sh
lastwave audio devices
lastwave audio inspect "album/track.flac"
lastwave audio play "album/track.flac"
lastwave audio play "album/track.flac" --eq 1000:-3:1 --normalize
lastwave audio play "album/track.flac" --speed 1.1 --sleep 1800
lastwave audio play "album/track.flac" --skip-silence
```

`inspect` decodes through a null output and prints parsed file metadata plus observed mpv properties. It does not test audio hardware. Playback prints telemetry after playback starts; Ctrl-C quits and cleans up the child process. A sleep timer exits after the requested number of seconds.

EQ accepts repeatable `frequency:gain:Q` bands. Invalid, infinite and NaN values are rejected. Processing options are per invocation and are not saved as presets. `--speed` uses mpv's pitch correction; separate pitch controls are deferred.

## Direct output requests

Use the exact device ID reported by `audio devices`:

```sh
lastwave audio play "album/track.flac" --device "YOUR_DEVICE_ID" --bit-perfect
```

Direct mode requires a supported WASAPI, CoreAudio or ALSA hardware device. It rejects software volume changes, EQ, normalization, silence removal and speed changes. An exclusive-output request is not proof of bit-perfect playback. Inspect the actual backend and source/output telemetry; unknown format fields stay unknown. Native hardware bit-perfect output remains unverified in v1.0.0.

mpv's sample format describes PCM storage width. A 24-bit FLAC can decode into 32-bit integer storage; the telemetry does not reinterpret that as a 32-bit recording. The file parser's bit depth and mpv's decoded/output sample formats describe different stages.

YouTube Music streams remain lossy. Owned FLAC/Hi-Res files are played at their actual source quality; no upsampling or conversion creates a lossless source.

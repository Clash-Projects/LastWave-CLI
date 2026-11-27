# Progress

## Current phase

Phase 0 — baseline and repository setup. Updated 2026-11-28 (Asia/Kolkata).

## Done

- Public repository created under Pyrexus/LastWave-CLI with project description and topics.
- Original project wordmark and introductory documentation added.
- Terminal, Desktop and Firebird source assessments, architecture and 47-row parity matrix published.
- Rust 1.100.1, mpv and Deno installed. Windows native compiler/SDK installation is in progress.
- Branded Rust workspace being prepared; Windows IPC and YouTube-only cleanup in progress.

## Next

1. Install and record the native build/runtime toolchains.
2. Build the untouched recursive terminal reference; run tests and demo.
3. Record baseline failures without weakening tests.
4. Complete architecture and parity analysis before feature implementation.

## Blockers and evidence

- Windows host; Rust, mpv and deno were absent from the initial PATH.
- No Linux subsystem or macOS runtime available locally. Those platforms remain **unverified** until CI or native runs provide evidence.
- No application code has been published yet. All product features remain **unverified**.

## Verification vocabulary

- **verified**: the relevant real command or end-to-end behavior ran successfully.
- **tested with fakes only**: automated behavior passed without the real service/device.
- **unverified**: not run, blocked, or currently failing. A build alone never proves playback.

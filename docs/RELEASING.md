# Preparing a release

The manual [release packaging workflow](../.github/workflows/release.yml) builds the selected source ref,
verifies the requested version against `Cargo.toml`, and packages six 64-bit targets:
Windows x86_64 and ARM64, Linux x86_64 and ARM64, and macOS Intel and Apple silicon. It
does not create a tag or publish a release. The ARM builds run on GitHub-hosted ARM64
images listed in the [runner reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).

1. Finish the formatting, strict Clippy, workspace tests and release-build checks for the
   release commit. Update the progress, parity evidence and changelog.
2. Set the workspace version to the release version, for example `1.0.0`, and regenerate
   `Cargo.lock`. Update `CHANGELOG.md` and the release notes, then commit the complete source tree.
3. Dispatch `release.yml` for that commit/ref with the same version. Inspect all six
   target jobs; each builds and runs `--version` and `--help` on a matching architecture.
   These smoke checks do not validate audio hardware.
4. Download `release-bundle`. Verify `SHA256SUMS` and each archive sidecar; inspect all
   archive contents and confirm they contain the matching version's binary, README,
   license, notice, changelog and documentation. Run the Windows binary's `--version`
   and `--help` locally when a matching Windows host is available.
5. Record the final CI/package run links and checksum-review results in `PROGRESS.md`.
   Create a `v1.0.0` tag at the verified source commit and a GitHub release with
   [the prepared notes](releases/1.0.0.md). Include all six archives, individual
   `.sha256` files and `SHA256SUMS`. Mark development versions as prereleases; final
   `1.0.0` is a regular release.
6. Confirm the public release tag, notes and all thirteen assets. Download the public
   checksum manifest and verify it against the reviewed bundle.

The workflow uses only read permissions and stores build artifacts for fourteen days.
Release creation, tags and publication are separate actions. The updater stays
disabled; do not enable it until archive names, checksums and replacement behavior are
validated on every supported platform.

An earlier alpha build cannot substitute for the final release: binaries, lockfile,
documentation and tag must all describe the version being published.

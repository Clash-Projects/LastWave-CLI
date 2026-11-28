# Preparing an alpha package

`Package alpha` is a manual GitHub Actions workflow. It builds the selected source ref,
verifies the requested version against `Cargo.toml`, and packages six 64-bit targets:
Windows x86_64 and ARM64, Linux x86_64 and ARM64, and macOS Intel and Apple silicon. It
does not create a tag or publish a release. The ARM builds run on GitHub-hosted ARM64
images listed in the [runner reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).

1. Finish the formatting, strict Clippy, workspace tests and release-build checks for the
   release commit. Update the progress, parity evidence and changelog.
2. Set the workspace version to the prerelease version, for example `0.1.0-alpha.1`, and
   regenerate `Cargo.lock`. Commit the complete source tree.
3. Dispatch `Package alpha` for that commit/ref with the same version. Inspect all six
   target jobs; each builds and runs `--version` and `--help` on a matching architecture.
   These smoke checks do not validate audio hardware.
4. Download `release-bundle`. Verify `SHA256SUMS` and each archive sidecar; inspect all
   archive contents and run the Windows binary's `--version` and `--help` locally when a
   matching Windows host is available.
5. Create the prerelease only after reviewing the completed bundle and evidence. Include
   all six archives, individual `.sha256` files, `SHA256SUMS`, and clear platform limits.

The workflow uses only read permissions and stores build artifacts for fourteen days.
Release creation, tags and publication are separate actions. The alpha updater stays
disabled; do not enable it until archive names, checksums and replacement behavior are
validated on every supported platform.

# Preparing an alpha package

`Package alpha` is a manual GitHub Actions workflow. It builds the source ref selected in
the workflow UI, verifies the requested version matches `Cargo.toml`, and packages Linux
x64, macOS Intel/Apple Silicon and Windows x64 binaries. It never creates a tag or publishes
a release. The runner labels follow the
[GitHub-hosted runner reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).

1. Finish the formatting, strict Clippy, workspace tests and release-build checks for the
   release commit. Update the progress, parity evidence and changelog.
2. Set the workspace version to the prerelease version, for example `0.1.0-alpha.1`, and
   regenerate `Cargo.lock`. Commit the complete source tree.
3. Dispatch `Package alpha` for that commit/ref with the same version. Inspect all four
   job results; a packaged binary is compilation evidence, not audio-hardware validation.
4. Download `release-bundle`. Verify `SHA256SUMS`; inspect archive contents and run the
   binary's `--version` and `--help` on each available native host.
5. Create the prerelease only after reviewing the completed bundle and evidence. Include
   the four archives, individual `.sha256` files, `SHA256SUMS`, and clear platform limits.

The workflow uses only read permissions and stores build artifacts for fourteen days.
Release creation, tags and publication are separate actions. The alpha updater stays
disabled; do not enable it until archive names, checksums and replacement behavior are
validated on every supported platform.

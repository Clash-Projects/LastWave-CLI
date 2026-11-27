#!/usr/bin/env sh
# Install the current source checkout; no remote script or dependency installer is executed.
set -eu
task_root=${CARGO_HOME:-"$HOME/.cargo"}
task_dry_run=0
while [ "$#" -gt 0 ]; do
    case "$1" in
        --root)
            [ "$#" -ge 2 ] || { echo '--root needs a directory' >&2; exit 2; }
            task_root=$2
            shift 2
            ;;
        --dry-run) task_dry_run=1; shift ;;
        *) echo 'Usage: sh scripts/install.sh [--root DIRECTORY] [--dry-run]' >&2; exit 2 ;;
    esac
done
command -v cargo >/dev/null 2>&1 || { echo 'Rust/Cargo is required.' >&2; exit 1; }
task_repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
[ -f "$task_repo/crates/lastwave/Cargo.toml" ] || { echo 'A complete source checkout is required.' >&2; exit 1; }
if [ "$task_dry_run" -eq 1 ]; then
    echo "Would install LastWave CLI from $task_repo to $task_root/bin"
    exit 0
fi
cargo install --locked --path "$task_repo/crates/lastwave" --root "$task_root" --force
echo "Installed to $task_root/bin. Put this directory on PATH."
echo 'Playback requires mpv, yt-dlp and Deno on PATH. Run lastwave doctor after installing them.'

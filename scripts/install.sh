#!/usr/bin/env sh
# Install LastWave CLI, companion playback tools, and register the `lastwave` command.
# Remote one-liner:
#   curl -fsSL https://raw.githubusercontent.com/Clash-Projects/LastWave-CLI/main/scripts/install.sh | sh
set -eu

REPO='Clash-Projects/LastWave-CLI'
HOME=${HOME:-"${USERPROFILE:-}"}
task_root=${LASTWAVE_INSTALL_ROOT:-"$HOME/.local"}
task_dry_run=0
task_from_source=0

while [ "$#" -gt 0 ]; do
    case "$1" in
        --root)
            [ "$#" -ge 2 ] || { echo '--root needs a directory' >&2; exit 2; }
            task_root=$2
            shift 2
            ;;
        --from-source) task_from_source=1; shift ;;
        --dry-run) task_dry_run=1; shift ;;
        *) echo 'Usage: sh scripts/install.sh [--root DIRECTORY] [--from-source] [--dry-run]' >&2; exit 2 ;;
    esac
done

detect_target() {
    os=$(uname -s)
    arch=$(uname -m)
    case "$os/$arch" in
        Linux/x86_64|Linux/amd64) echo 'x86_64-unknown-linux-gnu' ;;
        Linux/aarch64|Linux/arm64) echo 'aarch64-unknown-linux-gnu' ;;
        Darwin/x86_64) echo 'x86_64-apple-darwin' ;;
        Darwin/arm64|Darwin/aarch64) echo 'aarch64-apple-darwin' ;;
        *) echo "Unsupported platform: $os/$arch" >&2; exit 1 ;;
    esac
}

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    else
        shasum -a 256 "$1" | awk '{print $1}'
    fi
}

register_path() {
    bin_dir=$1
    case ":$PATH:" in
        *":$bin_dir:"*) return 0 ;;
    esac
    export PATH="$bin_dir:$PATH"
    line="export PATH=\"$bin_dir:\$PATH\""
    for rc in "$HOME/.profile" "$HOME/.bashrc" "$HOME/.zshrc"; do
        if [ -f "$rc" ] || [ "$rc" = "$HOME/.profile" ]; then
            if ! grep -F "$bin_dir" "$rc" >/dev/null 2>&1; then
                printf '\n# Added by LastWave CLI installer\n%s\n' "$line" >> "$rc"
            fi
        fi
    done
}

install_mpv() {
    if command -v mpv >/dev/null 2>&1; then
        return 0
    fi
    echo 'Installing mpv...'
    case "$(uname -s)" in
        Darwin)
            if command -v brew >/dev/null 2>&1; then
                brew install mpv
            else
                echo 'Install Homebrew (https://brew.sh) then run: brew install mpv' >&2
            fi
            ;;
        Linux)
            if command -v apt-get >/dev/null 2>&1; then
                sudo apt-get update && sudo apt-get install -y mpv
            elif command -v pacman >/dev/null 2>&1; then
                sudo pacman -Sy --noconfirm mpv
            elif command -v dnf >/dev/null 2>&1; then
                sudo dnf install -y mpv
            elif command -v zypper >/dev/null 2>&1; then
                sudo zypper install -y mpv
            else
                echo 'Install mpv with your package manager, then run: lastwave doctor' >&2
            fi
            ;;
    esac
}

install_from_release() {
    target=$1
    bin_dir=$2
    archive="lastwave-ytmusic-$target.tar.gz"
    api="https://api.github.com/repos/$REPO/releases/latest"
    release_json=$(curl -fsSL -H 'User-Agent: LastWave-CLI-Installer' "$api" 2>/dev/null || true)
    [ -n "$release_json" ] || return 1

    url=$(printf '%s' "$release_json" | tr ',' '\n' | grep -F "\"browser_download_url\":" | grep -F "$archive\"" | head -n1 | sed 's/.*"https:/https:/;s/".*//')
    [ -n "$url" ] || return 1

    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    curl -fsSL -H 'User-Agent: LastWave-CLI-Installer' "$url" -o "$tmp/$archive"

    sha_url=$(printf '%s' "$release_json" | tr ',' '\n' | grep -F "\"browser_download_url\":" | grep -F "$archive.sha256\"" | head -n1 | sed 's/.*"https:/https:/;s/".*//')
    if [ -n "$sha_url" ]; then
        want=$(curl -fsSL -H 'User-Agent: LastWave-CLI-Installer' "$sha_url" | awk '{print $1}')
        got=$(sha256_file "$tmp/$archive")
        [ "$got" = "$want" ] || { echo "SHA-256 mismatch: $got != $want" >&2; exit 1; }
    fi

    tar -xzf "$tmp/$archive" -C "$tmp"
    mkdir -p "$bin_dir"
    for tool in lastwave yt-dlp qjs; do
        if [ -f "$tmp/$tool" ]; then
            install -m 755 "$tmp/$tool" "$bin_dir/$tool"
        fi
    done
    [ -x "$bin_dir/lastwave" ]
}

install_from_source() {
    root_dir=$1
    command -v cargo >/dev/null 2>&1 || { echo 'No GitHub release found and Rust/Cargo is missing (https://rustup.rs).' >&2; exit 1; }
    script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" 2>/dev/null && pwd || true)
    repo_dir=''
    if [ -n "$script_dir" ] && [ -f "$script_dir/../crates/lastwave/Cargo.toml" ]; then
        repo_dir=$(CDPATH= cd -- "$script_dir/.." && pwd)
    else
        command -v git >/dev/null 2>&1 || { echo 'git is required to build from GitHub source.' >&2; exit 1; }
        clone_dir=$(mktemp -d)
        git clone --depth 1 "https://github.com/$REPO.git" "$clone_dir"
        repo_dir=$clone_dir
    fi
    cargo install --locked --path "$repo_dir/crates/lastwave" --root "$root_dir" --force
    if [ -n "${clone_dir:-}" ]; then
        rm -rf "$clone_dir"
    fi
}

target=$(detect_target)
bin_dir="$task_root/bin"

if [ "$task_dry_run" -eq 1 ]; then
    echo "Would install LastWave CLI ($target) and companion tools to $bin_dir and register PATH."
    exit 0
fi

installed=0
if [ "$task_from_source" -eq 0 ] && install_from_release "$target" "$bin_dir"; then
    installed=1
fi
if [ "$installed" -eq 0 ]; then
    echo 'Building LastWave CLI from source...'
    install_from_source "$task_root"
fi

install_mpv
register_path "$bin_dir"

if [ "$(uname -s)" = 'Linux' ] && [ -x "$bin_dir/lastwave" ]; then
    "$bin_dir/lastwave" launcher install >/dev/null 2>&1 || true
fi

"$bin_dir/lastwave" --version
echo "Installed to $bin_dir. Type 'lastwave' in a new terminal to launch."

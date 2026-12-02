#!/usr/bin/env bash
# Builds livesplit-rs in release mode and installs it for the current user:
#   ~/.cargo/bin/livesplit-rs (or $PREFIX/bin when PREFIX is set)
#   a desktop entry and icon under ~/.local/share
set -euo pipefail

cd "$(dirname "$0")"

prefix="${PREFIX:-$HOME/.cargo}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"

cargo build --release --locked

install -Dm755 target/release/livesplit-rs "$prefix/bin/livesplit-rs"

if [ "$(uname)" = "Linux" ]; then
	install -Dm644 assets/icon.svg "$data/icons/hicolor/scalable/apps/livesplit-rs.svg"
	install -Dm644 assets/icons/256x256.png "$data/icons/hicolor/256x256/apps/livesplit-rs.png"
	sed "s|^Exec=livesplit-rs|Exec=$prefix/bin/livesplit-rs|" assets/livesplit-rs.desktop \
		> "$data/applications/livesplit-rs.desktop"
	chmod 644 "$data/applications/livesplit-rs.desktop"
	command -v update-desktop-database >/dev/null && update-desktop-database "$data/applications" || true
	command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q "$data/icons/hicolor" 2>/dev/null || true
fi

echo "Installed livesplit-rs to $prefix/bin/livesplit-rs"

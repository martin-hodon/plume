#!/bin/sh
# Build plume and put it in ~/.local/bin, with its menu entry (GNOME's app grid) in ~/.local/share/applications.
set -e
cd "$(dirname "$0")"
cargo build --release
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/scalable/apps"
install -m 755 target/release/plume "$HOME/.local/bin/plume"
install -m 644 data/io.github.plume.Editor.svg "$HOME/.local/share/icons/hicolor/scalable/apps/"   # (the feather: data/icon.py)
sed "s|^Exec=plume|Exec=$HOME/.local/bin/plume|" data/plume.desktop > "$HOME/.local/share/applications/plume.desktop"
echo "installed: $HOME/.local/bin/plume (and plume in the app grid)"

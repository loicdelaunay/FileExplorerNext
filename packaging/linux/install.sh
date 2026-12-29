#!/bin/sh
# Installs File Explorer Next for this user only, in ~/.local (no root).
#   ./install.sh             install, or update
#   ./install.sh --remove    remove
set -eu

here=$(cd "$(dirname "$0")" && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
app=$HOME/.local/opt/FileExplorerNext
bin=$HOME/.local/bin/file-explorer-next
desktop=$data/applications/FileExplorerNext.desktop
icon=$data/icons/hicolor/256x256/apps/file-explorer-next.png

if [ "${1:-}" = --remove ]; then
    rm -f "$bin" "$desktop" "$icon" "$app/FileExplorerNext"
    rmdir "$app" 2>/dev/null || echo "The settings are kept in $app"
    exit 0
fi

mkdir -p "$app" "$(dirname "$bin")" "$(dirname "$desktop")" "$(dirname "$icon")"
# By renaming: it may be running.
cp "$here/FileExplorerNext" "$app/FileExplorerNext.new"
chmod 755 "$app/FileExplorerNext.new"
mv -f "$app/FileExplorerNext.new" "$app/FileExplorerNext"
ln -sf "$app/FileExplorerNext" "$bin"
cp "$here/file-explorer-next.png" "$icon"
sed "s|^Exec=file-explorer-next|Exec=\"$app/FileExplorerNext\"|" "$here/FileExplorerNext.desktop" > "$desktop"
if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$data/applications" || true
fi
echo "Installed. Start it from the applications menu, or with: $bin"

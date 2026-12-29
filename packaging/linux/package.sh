#!/bin/bash
# Makes the Linux archive (used by the updater) and the Debian package.
#   package.sh <binary> <output folder>
set -euo pipefail

binary=$1 out=$2
here=$(cd "$(dirname "$0")" && pwd)
version=$(grep -m1 '^version' "$here/../../Cargo.toml" | cut -d'"' -f2)
asset=FileExplorerNext-linux-$(uname -m)
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT

# Archive
dir=$work/$asset
mkdir "$dir"
install -m 755 "$binary" "$dir/FileExplorerNext"
install -m 755 "$here/install.sh" "$dir/"
install -m 644 "$here/FileExplorerNext.desktop" "$here/INSTALL.txt" "$dir/"
python3 "$here/../icon.py" "$dir/file-explorer-next.png" 256
tar -C "$work" --owner=0 --group=0 -czf "$out/$asset.tar.gz" "$asset"

# Debian package
deb=$work/deb
share=$deb/usr/share
install -D -m 755 "$binary" "$deb/usr/bin/file-explorer-next"
install -D -m 644 "$here/FileExplorerNext.desktop" "$share/applications/FileExplorerNext.desktop"
for size in 48 128 256 512; do
    mkdir -p "$share/icons/hicolor/${size}x$size/apps"
    python3 "$here/../icon.py" "$share/icons/hicolor/${size}x$size/apps/file-explorer-next.png" "$size"
done
mkdir -p "$share/doc/file-explorer-next" "$deb/DEBIAN"
cat > "$share/doc/file-explorer-next/copyright" <<END
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: File Explorer Next
Source: https://github.com/loicdelaunay/FileExplorerNext

Files: *
Copyright: the File Explorer Next authors
License: MIT
END
# Oldest C library it runs with (the optional functions do not count).
glibc=$(objdump -T "$binary" | grep '\*UND\*' | grep -v '^[^ ]* *w ' | grep -o 'GLIBC_[0-9.]*' | cut -d_ -f2 | sort -uV | tail -1)
cat > "$deb/DEBIAN/control" <<END
Package: file-explorer-next
Version: $version
Architecture: $(dpkg --print-architecture)
Maintainer: File Explorer Next <loicdelaunay@users.noreply.github.com>
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Depends: libc6 (>= $glibc), libgcc-s1, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libvulkan1 | libegl1
Recommends: libwayland-client0, mesa-vulkan-drivers | vulkan-icd, xdg-utils, xdg-desktop-portal
Section: utils
Priority: optional
Homepage: https://github.com/loicdelaunay/FileExplorerNext
Description: fast file manager in the style of the Windows File Explorer
 Tabs, thumbnails, previews (pictures, PDF, text), instant search, archives,
 resumable copies, dark and light themes.
END
chmod -R u=rwX,go=rX "$deb"
dpkg-deb --root-owner-group --build "$deb" "$out/$asset.deb"

cd "$out"
for f in "$asset.tar.gz" "$asset.deb"; do
    sha256sum "$f" > "$f.sha256"
done
ls -l

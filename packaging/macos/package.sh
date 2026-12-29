#!/bin/bash
# Makes the macOS application out of the binaries of both processors.
#   package.sh <x86_64 binary> <arm64 binary> <output folder>
# Result, in the output folder (which must not hold an earlier one):
# "File Explorer Next.app", and FileExplorerNext-macos-universal as .zip
# (used by the updater) and .dmg, with their checksums.
set -euo pipefail

x86=$1 arm=$2 out=$3
here=$(cd "$(dirname "$0")" && pwd)
version=$(grep -m1 '^version' "$here/../../Cargo.toml" | cut -d'"' -f2)
name="File Explorer Next"
asset=FileExplorerNext-macos-universal
app="$out/$name.app"

[ -e "$app" ] && { echo "$app already exists"; exit 1; }
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create "$x86" "$arm" -output "$app/Contents/MacOS/FileExplorerNext"
chmod 755 "$app/Contents/MacOS/FileExplorerNext"
sed -e "s/@VERSION@/$version/" -e "s/@MINIMUM@/${MACOSX_DEPLOYMENT_TARGET:?}/" "$here/Info.plist" > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
cp -R "$here/en.lproj" "$here/fr.lproj" "$app/Contents/Resources/"
plutil -lint "$app/Contents/Resources/en.lproj/InfoPlist.strings" "$app/Contents/Resources/fr.lproj/InfoPlist.strings"
python3 "$here/../icon.py" "$app/Contents/Resources/AppIcon.icns"

# No developer account: an ad-hoc signature (Apple processors refuse to run
# unsigned programs).
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict --verbose=2 "$app"

ditto -c -k --sequesterRsrc --keepParent "$app" "$out/$asset.zip"

stage=$(mktemp -d)
trap 'rm -rf "${stage:?}"' EXIT
ditto "$app" "$stage/$name.app"
ln -s /Applications "$stage/Applications"
# The disk image service of the CI machines is sometimes busy.
for try in 1 2 3 4 5; do
    hdiutil create -volname "$name" -srcfolder "$stage" -fs HFS+ -format UDZO -ov "$out/$asset.dmg" && break
    [ "$try" = 5 ] && exit 1
    sleep 10
done

cd "$out"
for f in "$asset.zip" "$asset.dmg"; do
    shasum -a 256 "$f" > "$f.sha256"
done
ls -l

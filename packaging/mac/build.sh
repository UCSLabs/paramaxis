#!/bin/sh
# Puts the release build into Paramaxis.app, and that into a disk image.
#   packaging/mac/build.sh [folder to put them in]
# Build first: cargo build --release
#
# It is signed for this Mac only. Others refuse it until it is signed with a
# Developer ID and notarised by Apple: give the name of one in SIGN_AS to sign
# with that instead. Notarising is a step of its own afterwards.
set -eu
cd "$(dirname "$0")/../.."
out=${1:-target/mac}
app=$out/Paramaxis.app
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

mkdir -p "$out" "$work/Paramaxis.iconset"
for size in 16 32 128 256 512; do
	double=$((size * 2))
	sips -s format png -z $size $size packaging/icon.svg \
		--out "$work/Paramaxis.iconset/icon_${size}x${size}.png" >/dev/null
	sips -s format png -z $double $double packaging/icon.svg \
		--out "$work/Paramaxis.iconset/icon_${size}x${size}@2x.png" >/dev/null
done

# Made aside and then swapped in, so nothing of an older one is left in it.
new=$work/Paramaxis.app
mkdir -p "$new/Contents/MacOS" "$new/Contents/Resources"
iconutil -c icns -o "$new/Contents/Resources/Paramaxis.icns" "$work/Paramaxis.iconset"
sed "s/@VERSION@/$version/" packaging/mac/Info.plist >"$new/Contents/Info.plist"
plutil -lint -s "$new/Contents/Info.plist"
cp target/release/paramaxis target/release/paramaxis-cli "$new/Contents/MacOS/"
if [ -n "${SIGN_AS:-}" ]; then
	set -- --options runtime --timestamp --sign "$SIGN_AS"
else
	set -- --sign -
fi
codesign --force "$@" "$new/Contents/MacOS/paramaxis-cli"
codesign --force "$@" "$new"
codesign --verify --strict --deep "$new"
rm -rf "$app"
mv "$new" "$app"

mkdir "$work/disk"
cp -R "$app" "$work/disk/"
ln -s /Applications "$work/disk/Applications"
hdiutil create -quiet -ov -fs HFS+ -format UDZO -volname Paramaxis \
	-srcfolder "$work/disk" "$out/Paramaxis-$version.dmg"
echo "$app and $out/Paramaxis-$version.dmg"

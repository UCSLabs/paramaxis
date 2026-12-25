#!/bin/sh
# Puts the release build into Paramaxis.app, and that into a disk image, and
# paramaxis-cli on its own into a zip:
#   packaging/mac/build.sh [folder to put them in]
# Build first: cargo build --release -p paramaxis -p paramaxis-mcp
# With ARCH=universal, for Apple silicon and Intel Macs in one, build both first:
#   cargo build --release -p paramaxis -p paramaxis-mcp \
#     --target aarch64-apple-darwin --target x86_64-apple-darwin
#
# It is signed for this Mac only. Others refuse it until it is signed with a
# Developer ID and notarised by Apple: give the name of one in SIGN_AS, such as
# "Developer ID Application: UCS Labs (TEAMID)", to sign with that instead. Give
# NOTARY_PROFILE as well, the name that `xcrun notarytool store-credentials`
# saved the Apple ID under, and the disk image is sent to Apple, waited for and
# has the result stapled to it, so that it opens without asking the network.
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
if [ "${ARCH:-}" = universal ]; then
	arch=universal
	for program in paramaxis paramaxis-cli; do
		lipo -create -output "$work/$program" \
			target/aarch64-apple-darwin/release/$program target/x86_64-apple-darwin/release/$program
		lipo -info "$work/$program"
	done
else
	arch=$(uname -m)
	cp target/release/paramaxis target/release/paramaxis-cli "$work/"
fi
cp "$work/paramaxis" "$work/paramaxis-cli" "$new/Contents/MacOS/"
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
dmg=$out/paramaxis-$version-macos-$arch.dmg
hdiutil create -quiet -ov -fs HFS+ -format UDZO -volname Paramaxis \
	-srcfolder "$work/disk" "$dmg"
if [ -n "${SIGN_AS:-}" ]; then
	codesign --force --timestamp --sign "$SIGN_AS" "$dmg"
fi
if [ -n "${NOTARY_PROFILE:-}" ]; then
	if [ -z "${SIGN_AS:-}" ]; then
		echo "NOTARY_PROFILE needs SIGN_AS too: Apple notarises only what a Developer ID signed." >&2
		exit 1
	fi
	xcrun notarytool submit "$dmg" --keychain-profile "$NOTARY_PROFILE" --wait
	xcrun stapler staple "$dmg"
	xcrun stapler staple "$app"
	spctl --assess --type open --context context:primary-signature --verbose "$dmg"
fi

# paramaxis-cli on its own, for assistants and scripts, signed as the app is.
cli=$work/paramaxis-cli-$version-macos-$arch
mkdir "$cli"
cp "$app/Contents/MacOS/paramaxis-cli" LICENSE-MIT LICENSE-APACHE README.md "$cli/"
zip=$out/paramaxis-cli-$version-macos-$arch.zip
rm -f "$zip"
ditto -c -k --norsrc --noextattr --keepParent "$cli" "$zip"
"$cli/paramaxis-cli" --version
echo "$app, $dmg and $zip"

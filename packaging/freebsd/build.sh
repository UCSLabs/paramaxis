#!/bin/sh
# Builds Paramaxis for FreeBSD and packs it, with what installs it, in
# target/freebsd. Unpack it anywhere and run install.sh, as on Linux.
#   packaging/freebsd/build.sh
# Needs Rust, and the libraries the window uses: pkg install libxkbcommon
# wayland libX11 libXcursor libXrandr libXi vulkan-loader mesa-libs. Open and
# Save use the desktop portal (xdg-desktop-portal), where the desktop has one.
set -eu
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
case $(uname -m) in
amd64 | x86_64) arch=x86_64 ;;
arm64 | aarch64) arch=aarch64 ;;
*)
	echo "no FreeBSD build for $(uname -m)" >&2
	exit 2
	;;
esac
cargo build --release --locked -p paramaxis -p paramaxis-mcp
bin=${CARGO_TARGET_DIR:-target}/release
name=paramaxis-$version-freebsd-$arch
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
pack=$work/$name
# The same files as on Linux. BSD install has no -D, so the folders come first.
id=io.github.ucslabs.paramaxis
date=$(git log -1 --format=%cs 2>/dev/null || date -u +%F)
mkdir -p "$pack/bin" "$pack/share/applications" "$pack/share/mime/packages" \
	"$pack/share/icons/hicolor/scalable/apps" "$pack/share/metainfo" "$pack/share/doc/paramaxis"
install -m 755 "$bin/paramaxis" "$bin/paramaxis-cli" "$pack/bin/"
strip "$pack/bin/paramaxis" "$pack/bin/paramaxis-cli"
install -m 644 packaging/linux/$id.desktop "$pack/share/applications/"
install -m 644 packaging/linux/$id.xml "$pack/share/mime/packages/"
install -m 644 packaging/icon.svg "$pack/share/icons/hicolor/scalable/apps/$id.svg"
sed -e "s/@VERSION@/$version/" -e "s/@DATE@/$date/" packaging/linux/$id.metainfo.xml.in \
	>"$pack/share/metainfo/$id.metainfo.xml"
install -m 644 LICENSE-MIT LICENSE-APACHE README.md CHANGES.md "$pack/share/doc/paramaxis/"
install -m 755 packaging/linux/install.sh "$pack/"
mkdir -p target/freebsd
tar -C "$work" -czf "target/freebsd/$name.tar.gz" "$name"
"$pack/bin/paramaxis-cli" --version
echo "target/freebsd/$name.tar.gz"

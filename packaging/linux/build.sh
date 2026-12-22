#!/bin/sh
# Builds Paramaxis for Linux and packs it, with what installs it, in
# target/linux. Unpack it anywhere and run install.sh.
#   packaging/linux/build.sh
# Needs Rust, and for building the development files of xkbcommon and Wayland
# (on Debian and Ubuntu: libxkbcommon-dev libwayland-dev). Open and Save use the
# desktop portal, which most desktops have.
set -eu
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(uname -m)
cargo build --release --locked -p paramaxis -p paramaxis-mcp
name=paramaxis-$version-linux-$arch
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
pack=$work/$name
mkdir -p "$pack/bin" "$pack/share/applications" "$pack/share/mime/packages" \
	"$pack/share/icons/hicolor/scalable/apps"
cp target/release/paramaxis target/release/paramaxis-cli "$pack/bin/"
cp packaging/linux/paramaxis.desktop "$pack/share/applications/"
cp packaging/linux/paramaxis.xml "$pack/share/mime/packages/"
cp packaging/icon.svg "$pack/share/icons/hicolor/scalable/apps/paramaxis.svg"
cp packaging/linux/install.sh "$pack/"
mkdir -p target/linux
tar -C "$work" -czf "target/linux/$name.tar.gz" "$name"
echo "target/linux/$name.tar.gz"

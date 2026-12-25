#!/usr/bin/env bash
# Makes the Flatpak of a Linux .tar.gz that build.sh made, for this processor:
#   target/linux/paramaxis-VERSION-linux-ARCH.flatpak
#
#   packaging/linux/flatpak.sh [--no-test] [the .tar.gz]
#
# Needs flatpak and flatpak-builder (and on Ubuntu librsvg2-common, for the
# icon); the freedesktop runtime and SDK are installed for this user from
# Flathub. Unless --no-test, the Flatpak is then installed for this user and
# `paramaxis-cli --version` is run in it.
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$(pwd)
id=io.github.ucslabs.paramaxis
flathub=https://dl.flathub.org/repo/flathub.flatpakrepo

test=1
tarball=
while [ $# -gt 0 ]; do
	case $1 in
	--no-test) test=0; shift ;;
	-*) echo "unknown argument: $1" >&2; exit 2 ;;
	*) tarball=$1; shift ;;
	esac
done
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
case $(uname -m) in
x86_64) arch=x86_64 ;;
aarch64 | arm64) arch=aarch64 ;;
*) echo "no Flatpak for $(uname -m)" >&2; exit 2 ;;
esac
name=paramaxis-$version-linux-$arch
tarball=${tarball:-target/linux/$name.tar.gz}
[ -f "$tarball" ] || { echo "$tarball is not there: make it first with packaging/linux/build.sh --formats tar" >&2; exit 1; }

work=$root/target/flatpak
rm -rf "$work"
mkdir -p "$work/stage"
tar -xzf "$tarball" -C "$work/stage" --strip-components=1
[ -x "$work/stage/bin/paramaxis" ] || { echo "$tarball has no bin/paramaxis" >&2; exit 1; }
cp "packaging/linux/flatpak/$id.yml" "$work/$id.yml"

flatpak remote-add --user --if-not-exists flathub "$flathub"
# No FUSE on CI runners and in containers.
flatpak-builder --user --install-deps-from=flathub --disable-rofiles-fuse --force-clean \
	--default-branch=stable --repo="$work/repo" --state-dir="$work/state" "$work/build" "$work/$id.yml"
out=$root/target/linux/$name.flatpak
mkdir -p "$root/target/linux"
# So that installing it fetches the runtime from Flathub when it is not there.
flatpak build-bundle --runtime-repo="$flathub" "$work/repo" "$out" $id stable
echo "$out"

if [ $test = 1 ]; then
	flatpak install --user -y --noninteractive --reinstall "$out"
	flatpak run --command=paramaxis-cli $id --version
fi

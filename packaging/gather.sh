#!/usr/bin/env bash
# Gathers a release's files from the folders the Release workflow downloaded
# its builds into, one folder each, checking that each build gave exactly the
# files it makes and no other's:
#   packaging/gather.sh VERSION BUILT DIST
# FreeBSD's is the only build that may be missing.
set -euo pipefail
version=${1:?usage: packaging/gather.sh VERSION BUILT DIST}
built=${2:?}
dist=${3:?}
mkdir -p "$dist"

# take BUILD FILE...: the files that build makes, and no others.
take() {
  local from=$built/dist-$1 have want
  shift
  have=$(find "$from" -mindepth 1 -printf '%P\n' 2>/dev/null | LC_ALL=C sort)
  want=$(printf '%s\n' "$@" | LC_ALL=C sort)
  if [ "$have" != "$want" ]; then
    printf '::error::the %s build should give only\n%s\nand gave:\n%s\n' "${from##*/dist-}" "$want" "$have"
    exit 1
  fi
  for file in "$@"; do cp -- "$from/$file" "$dist/"; done
}

p=paramaxis-$version
take mac "$p-macos-universal.dmg" "paramaxis-cli-$version-macos-universal.zip"
for arch in x64 x86 arm64; do
  take "windows-$arch" "$p-windows-$arch.msi" "$p-windows-$arch-portable.zip"
done
for arch in x86_64 aarch64; do
  take "linux-$arch" "$p-linux-$arch.tar.gz" "$p-linux-$arch.deb" "$p-linux-$arch.rpm" \
    "$p-linux-$arch.AppImage" "$p-linux-$arch.AppImage.zsync"
  take "flatpak-$arch" "$p-linux-$arch.flatpak"
done
if [ -d "$built/dist-freebsd" ] && [ -n "$(ls -A "$built/dist-freebsd")" ]; then
  take freebsd "$p-freebsd-x86_64.tar.gz"
else
  echo "::warning::no FreeBSD build: the release is without it, and its notes need FreeBSD taken out. See the freebsd job's log."
fi
others=$(find "$built" -mindepth 1 -maxdepth 1 -printf '%P\n' |
  grep -vxE 'dist-(mac|windows-(x64|x86|arm64)|(linux|flatpak)-(x86_64|aarch64)|freebsd)' || true)
if [ -n "$others" ]; then
  printf '::error::builds that are not expected:\n%s\n' "$others"
  exit 1
fi
ls -l "$dist"

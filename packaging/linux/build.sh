#!/usr/bin/env bash
# Builds Paramaxis for Linux and packs it in target/linux, for the processor it
# is built on (x86_64 or aarch64):
#   paramaxis-VERSION-linux-ARCH.tar.gz          unpack anywhere and run install.sh
#   paramaxis-VERSION-linux-ARCH.deb             Debian, Ubuntu and the like
#   paramaxis-VERSION-linux-ARCH.rpm             Fedora, openSUSE and the like
#   paramaxis-VERSION-linux-ARCH.AppImage        any of them; one file to run
#   paramaxis-VERSION-linux-ARCH.AppImage.zsync  what an AppImage updater fetches the changes by
#
#   packaging/linux/build.sh [--skip-build] [--formats "tar deb rpm appimage"]
#
# Needs Rust, and for building the development files of xkbcommon and Wayland
# (on Debian and Ubuntu: libxkbcommon-dev libwayland-dev). The .deb and .rpm
# need nfpm (https://nfpm.goreleaser.com), the .zsync needs zsyncmake (the zsync
# package), and the AppImage's tool and runtime are pinned releases, fetched
# into target/ and checked against their sha256. Build on an old Linux (the
# release builds on Ubuntu 22.04, glibc 2.35), so that the program runs on newer
# ones. Open and Save use the desktop portal, which most desktops have.
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$(pwd)
here=$root/packaging/linux
id=io.github.ucslabs.paramaxis

skip_build=0
formats="tar deb rpm appimage"
while [ $# -gt 0 ]; do
	case $1 in
	--skip-build) skip_build=1; shift ;;
	--formats) formats=$2; shift 2 ;;
	*) echo "unknown argument: $1" >&2; exit 2 ;;
	esac
done
has() { case " $formats " in *" $1 "*) return 0 ;; *) return 1 ;; esac; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
case $(uname -m) in
x86_64) arch=x86_64 deb_arch=amd64 ;;
aarch64 | arm64) arch=aarch64 deb_arch=arm64 ;;
*) echo "no Linux build for $(uname -m)" >&2; exit 2 ;;
esac
date=$(git log -1 --format=%cs 2>/dev/null || date -u +%F)
name=paramaxis-$version-linux-$arch
target=${CARGO_TARGET_DIR:-target}
out=$root/target/linux
mkdir -p "$out"

if [ $skip_build = 0 ]; then
	cargo build --release --locked -p paramaxis -p paramaxis-mcp
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# One tree of files, under usr/, that every format is made from.
usr=$work/root/usr
install -Dm755 "$target/release/paramaxis" "$usr/bin/paramaxis"
install -Dm755 "$target/release/paramaxis-cli" "$usr/bin/paramaxis-cli"
strip "$usr/bin/paramaxis" "$usr/bin/paramaxis-cli"
install -Dm644 "$here/$id.desktop" "$usr/share/applications/$id.desktop"
install -Dm644 "$here/$id.xml" "$usr/share/mime/packages/$id.xml"
install -Dm644 packaging/icon.svg "$usr/share/icons/hicolor/scalable/apps/$id.svg"
mkdir -p "$usr/share/metainfo"
sed -e "s/@VERSION@/$version/" -e "s/@DATE@/$date/" "$here/$id.metainfo.xml.in" \
	>"$usr/share/metainfo/$id.metainfo.xml"
for f in LICENSE-MIT LICENSE-APACHE README.md CHANGES.md; do
	install -Dm644 "$f" "$usr/share/doc/paramaxis/$f"
done
if command -v desktop-file-validate >/dev/null; then
	desktop-file-validate "$usr/share/applications/$id.desktop"
fi
if command -v appstreamcli >/dev/null; then
	appstreamcli validate --no-net --explain "$usr/share/metainfo/$id.metainfo.xml"
fi

if has tar; then
	cp -R "$usr" "$work/$name"
	install -m755 "$here/install.sh" "$work/$name/install.sh"
	tar -C "$work" -czf "$out/$name.tar.gz" "$name"
	echo "$out/$name.tar.gz"
fi

if has deb || has rpm; then
	command -v nfpm >/dev/null || { echo "nfpm is needed for the .deb and .rpm (https://nfpm.goreleaser.com)" >&2; exit 1; }
	# nfpm puts in the environment's values, but not in the paths of the files.
	sed "s|@ROOT@|$work/root|g" "$here/nfpm.yaml" >"$work/nfpm.yaml"
	for format in deb rpm; do
		if has $format; then
			VERSION=$version NFPM_ARCH=$deb_arch nfpm package -f "$work/nfpm.yaml" -p $format -t "$out/$name.$format"
		fi
	done
fi

if has appimage; then
	appdir=$work/Paramaxis.AppDir
	mkdir -p "$appdir"
	cp -R "$work/root/usr" "$appdir/usr"
	ln -s usr/bin/paramaxis "$appdir/AppRun"
	cp "$here/$id.desktop" "$appdir/$id.desktop"
	cp packaging/icon.svg "$appdir/$id.svg"
	ln -s "$id.svg" "$appdir/.DirIcon"
	# appimagetool 1.9.1 and the type 2 runtime of 20251108, pinned and checked;
	# left to itself appimagetool would fetch the runtime from a release that moves.
	#   https://github.com/AppImage/appimagetool/releases/tag/1.9.1
	#   https://github.com/AppImage/type2-runtime/releases/tag/20251108
	case $arch in
	x86_64)
		tool_sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
		runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
	aarch64)
		tool_sha=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
		runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
	esac
	# fetch URL FILE SHA256: unless a copy with that sha256 is there already.
	fetch() {
		if [ -f "$2" ] && echo "$3  $2" | sha256sum -c --status -; then return; fi
		curl --proto '=https' --tlsv1.2 -fsSL -o "$2.part" "$1"
		if ! echo "$3  $2.part" | sha256sum -c --status -; then
			rm -f "$2.part"
			echo "$1 does not match its pinned sha256" >&2
			exit 1
		fi
		mv "$2.part" "$2"
	}
	tools=$root/target/appimage
	mkdir -p "$tools"
	tool=$tools/appimagetool-1.9.1-$arch.AppImage
	runtime=$tools/runtime-20251108-$arch
	fetch "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage" "$tool" $tool_sha
	fetch "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch" "$runtime" $runtime_sha
	chmod +x "$tool"
	# The update information: an AppImage updater finds the newest release's
	# .zsync and fetches only what changed. A fork's points at the fork.
	repo=${GITHUB_REPOSITORY:-UCSLabs/paramaxis}
	update="gh-releases-zsync|${repo%%/*}|${repo#*/}|latest|paramaxis-*-linux-$arch.AppImage.zsync"
	rm -f "$out/$name.AppImage" "$out/$name.AppImage.zsync"
	# Without FUSE, as on CI. appimagetool writes the .zsync where it runs.
	(cd "$out" && ARCH=$arch APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream \
		--runtime-file "$runtime" -u "$update" "$appdir" "$out/$name.AppImage")
	echo "$out/$name.AppImage"
	if [ -s "$out/$name.AppImage.zsync" ]; then
		echo "$out/$name.AppImage.zsync"
	elif [ -n "${CI:-}" ]; then
		echo "zsyncmake is not here, so there is no $name.AppImage.zsync" >&2
		exit 1
	else
		echo "zsyncmake is not here, so there is no $name.AppImage.zsync"
	fi
fi

"$usr/bin/paramaxis-cli" --version

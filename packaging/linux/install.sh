#!/bin/sh
# Installs Paramaxis for this user, in ~/.local, or for everyone with
#   sudo ./install.sh /usr/local
# and opens .paramaxis files with it.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
to=${1:-$HOME/.local}
id=io.github.ucslabs.paramaxis
mkdir -p "$to/bin" "$to/share/applications" "$to/share/mime/packages" \
	"$to/share/icons/hicolor/scalable/apps" "$to/share/metainfo"
cp "$here/bin/paramaxis" "$here/bin/paramaxis-cli" "$to/bin/"
cp "$here/share/applications/$id.desktop" "$to/share/applications/"
cp "$here/share/mime/packages/$id.xml" "$to/share/mime/packages/"
cp "$here/share/icons/hicolor/scalable/apps/$id.svg" "$to/share/icons/hicolor/scalable/apps/"
cp "$here/share/metainfo/$id.metainfo.xml" "$to/share/metainfo/"
# What 0.1.1 and earlier installed, under the old names.
rm -f "$to/share/applications/paramaxis.desktop" "$to/share/mime/packages/paramaxis.xml" \
	"$to/share/icons/hicolor/scalable/apps/paramaxis.svg"
# Not every desktop has these; without them it works, only not by double-click.
command -v update-mime-database >/dev/null && update-mime-database "$to/share/mime" || true
command -v update-desktop-database >/dev/null && update-desktop-database "$to/share/applications" || true
command -v xdg-mime >/dev/null && xdg-mime default $id.desktop application/x-paramaxis || true
echo "Paramaxis is in $to/bin. Make sure that is on your PATH."

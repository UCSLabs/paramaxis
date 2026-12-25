
## Installing

Paramaxis for Windows, macOS, Linux and FreeBSD. Every file is listed with its SHA-256 in
`SHA256SUMS.txt`.

| Platform | File | |
|---|---|---|
| Windows 10/11 (x64, x86, ARM64) | `paramaxis-@VERSION@-windows-<arch>.msi` | Installer for everyone on the computer: Program Files\Paramaxis and the Start menu. `.paramaxis` files open with it, and IFC files offer it under Open with. `paramaxis-cli.exe` is installed next to the app. Uninstall from Installed apps. If you have 0.1.1 or earlier, uninstall that first: it was a different installer. |
| | `paramaxis-@VERSION@-windows-<arch>-portable.zip` | Portable: unzip anywhere and run `paramaxis.exe`; `paramaxis-cli.exe` is in it too. Registers nothing. |
| macOS 11+ (Apple silicon and Intel) | `paramaxis-@VERSION@-macos-universal.dmg` | Drag Paramaxis to Applications. `.paramaxis` files open with it when double-clicked. |
| | `paramaxis-cli-@VERSION@-macos-universal.zip` | The command line and MCP server alone. |
| Linux x86_64 and aarch64 (glibc 2.35+: Ubuntu 22.04, Debian 12, Fedora 36, or newer) | `paramaxis-@VERSION@-linux-<arch>.AppImage` | `chmod +x` and run it (if it does not start, add `--appimage-extract-and-run`). The `.zsync` beside it lets an AppImage updater fetch only what changed. |
| | `paramaxis-@VERSION@-linux-<arch>.deb` / `.rpm` | `sudo apt install ./paramaxis-*.deb` or `sudo dnf install ./paramaxis-*.rpm`. |
| | `paramaxis-@VERSION@-linux-<arch>.flatpak` | `flatpak install --user paramaxis-*.flatpak` (the freedesktop runtime comes from Flathub). |
| | `paramaxis-@VERSION@-linux-<arch>.tar.gz` | `bin/paramaxis`, `bin/paramaxis-cli`, the menu entry, file type and icon under `share/`. Unpack it and run `./install.sh`: it installs in `~/.local`, or for everyone with `sudo ./install.sh /usr/local`. |
| FreeBSD 15 (x86_64) | `paramaxis-@VERSION@-freebsd-x86_64.tar.gz` | The same as the Linux `.tar.gz`, with `./install.sh`. It needs `pkg install libxkbcommon wayland libX11 libXcursor libXrandr libXi vulkan-loader mesa-libs`. |

The Windows files are signed by UCS Care Group Limited; SmartScreen may still ask at first. The
macOS files are not yet signed with an Apple certificate, so macOS refuses the app the first time:
open Paramaxis, close the warning, go to System Settings > Privacy & Security, scroll down and
choose Open Anyway.

## Checking a download

Compare the file's SHA-256 with its line in `SHA256SUMS.txt`: `shasum -a 256 FILE` on a Mac,
`Get-FileHash FILE` in PowerShell, `sha256sum FILE` on Linux and `sha256 FILE` on FreeBSD.

`SHA256SUMS.txt` itself is signed, where the release has the signature files:

- `SHA256SUMS.txt.sig` with Paramaxis's own key, `packaging/release-key.pem` in the repository:
  `openssl pkeyutl -verify -rawin -pubin -inkey release-key.pem -in SHA256SUMS.txt -sigfile <(base64 -d < SHA256SUMS.txt.sig)`
  (OpenSSL 3 or later).
- `SHA256SUMS.txt.asc` with GPG, by the key in `packaging/release-gpg.asc`:
  `gpg --import release-gpg.asc && gpg --verify SHA256SUMS.txt.asc SHA256SUMS.txt`. Each `.deb`
  carries a GPG signature by the same key.

`paramaxis-@VERSION@.intoto.jsonl` says which run of the Release workflow, at which commit, made
each file. `gh attestation verify FILE -R UCSLabs/paramaxis` checks one with GitHub's command line.

Structural, heating and cooling, and energy results are indicative only and have not been checked
by an engineer.

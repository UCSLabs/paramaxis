# Building the packages

Each platform's package is made by a script in `packaging`. The `Release` workflow runs them all
and makes a draft release from what they make; `docs/releasing.md` says how, and how to check it.

## macOS

After `cargo build --release`:

    packaging/mac/build.sh

It goes in `target/mac`, for the kind of processor that it was built on (or for both, with
`ARCH=universal`), with `paramaxis-cli` on its own in a zip, and is signed for that Mac only
until there is a developer account to sign it for others. The icon is `packaging/icon.svg`.

## Windows

On Windows with Rust and WiX 5:

    pwsh packaging\windows\build.ps1 -Arch x64

`-Arch` is `x64`, `x86` or `arm64`. The installer goes in `target\windows` with a portable zip,
installs for everyone on the computer, and opens `.paramaxis` files when they are double-clicked.
Printing there sends a PDF through whatever reads PDFs, if it can print to a chosen printer;
otherwise use Preview.

## Linux

With Rust and the development files of xkbcommon and Wayland:

    packaging/linux/build.sh --formats tar

It packs the program in `target/linux` with `install.sh`, which puts it in `~/.local` with a menu
entry and the `.paramaxis` file type. Without `--formats` it makes the `.deb`, `.rpm` and AppImage
too (with nfpm and appimagetool), and `packaging/linux/flatpak.sh` makes a Flatpak of it.

## FreeBSD

`packaging/freebsd/build.sh` does the same as the Linux `.tar.gz`, in `target/freebsd`.

## On GitHub

`.github/workflows/build.yml` builds and tests the Mac, Windows and Linux builds on every change,
and keeps what each installs from; `.github/workflows/freebsd.yml` does FreeBSD every night, in a
FreeBSD VM.

## Installing

**Mac (Apple silicon), `.dmg`.** Open it and drag Paramaxis to Applications. This build is not
notarised by Apple, so macOS refuses it the first time: open Paramaxis, close the warning, go to
System Settings > Privacy & Security, scroll down and choose Open Anyway.

**Windows (x64), `.exe`.** Run the installer. Its publisher is UCS Care Group Limited.

**Linux (x86_64), `.tar.gz`.** Unpack it and run `./install.sh` in the folder. It installs in
`~/.local`; `sudo ./install.sh /usr/local` installs for everyone. It needs glibc 2.35 or later:
Ubuntu 22.04, Debian 12, Fedora 36, or newer.

**FreeBSD (x86_64), `.tar.gz`.** Unpack it and run `./install.sh` in the folder, as on Linux. It is
built on FreeBSD 15.1 and needs `pkg install libxkbcommon wayland libX11 libXcursor libXrandr libXi
vulkan-loader mesa-libs`. A release whose FreeBSD build failed has no FreeBSD file.

## Checking a download

Compare the file's SHA-256 with its line in `SHA256SUMS.txt`:

- Mac: `shasum -a 256 FILE`
- Windows (PowerShell): `Get-FileHash FILE`
- Linux: `sha256sum FILE`
- FreeBSD: `sha256 FILE`

Structural, heating and cooling, and energy results are indicative only and have not been checked
by an engineer.

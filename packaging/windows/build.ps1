# Builds Paramaxis for Windows and packs it in target\windows:
#   paramaxis-VERSION-windows-ARCH.msi            the installer, for everyone on the computer
#   paramaxis-VERSION-windows-ARCH-portable.zip   the two programs, to run from anywhere
#   pwsh packaging\windows\build.ps1 [-Arch x64|x86|arm64]
# Needs Rust with the target of that processor (rustup target add), the MSVC
# build tools for it, and WiX 5 with its UI and Util extensions:
#   dotnet tool install --global wix --version 5.0.2
#   wix extension add -g WixToolset.UI.wixext/5.0.2 WixToolset.Util.wixext/5.0.2
#
#   -BuildOnly   build the programs and stop
#   -SkipBuild   pack what is already in target\TARGET\release
#   -Sign        sign the programs, then the installer, with sign.ps1 beside this
# Without -Sign nothing is signed, and Windows warns that the publisher is unknown.
# The programs carry the C runtime in them, so nothing else need be installed.
param(
    [ValidateSet('x64', 'x86', 'arm64')] [string] $Arch = 'x64',
    [switch] $BuildOnly, [switch] $SkipBuild, [switch] $Sign
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
Set-Location $root
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($BuildOnly -and ($SkipBuild -or $Sign)) { throw '-BuildOnly goes on its own' }
$target = @{ x64 = 'x86_64-pc-windows-msvc'; x86 = 'i686-pc-windows-msvc'; arm64 = 'aarch64-pc-windows-msvc' }[$Arch]
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$bin = Join-Path $targetDir "$target\release"

function Invoke-Native([string] $What, [scriptblock] $Block) {
    & $Block
    if ($LASTEXITCODE -ne 0) { throw "$What failed with exit code $LASTEXITCODE" }
}

if (-not $SkipBuild) {
    # The C runtime in the programs, for this target only (not for build scripts).
    $flags = 'CARGO_TARGET_' + ($target.ToUpper() -replace '-', '_') + '_RUSTFLAGS'
    [Environment]::SetEnvironmentVariable($flags, '-C target-feature=+crt-static')
    Invoke-Native 'cargo build' { cargo build --release --locked -p paramaxis -p paramaxis-mcp --target $target }
}
if ($BuildOnly) { exit 0 }

# Each program is for the processor its name says, the app opens no console
# and the command line does (PE subsystem 2 and 3).
$machine = @{ x64 = 0x8664; x86 = 0x14C; arm64 = 0xAA64 }[$Arch]
foreach ($check in @(@('paramaxis.exe', 2), @('paramaxis-cli.exe', 3))) {
    $bytes = [IO.File]::ReadAllBytes((Join-Path $bin $check[0]))
    $pe = [BitConverter]::ToInt32($bytes, 0x3C)
    $m = [BitConverter]::ToUInt16($bytes, $pe + 4)
    $subsystem = [BitConverter]::ToUInt16($bytes, $pe + 0x5C)
    if ($m -ne $machine) { throw "$($check[0]) is for machine 0x$('{0:X}' -f $m), not $Arch" }
    if ($subsystem -ne $check[1]) { throw "$($check[0]) has PE subsystem $subsystem, not $($check[1])" }
}

$out = Join-Path $root 'target\windows'
$stage = Join-Path $root "target\windows-package\$Arch"
Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $stage, $out | Out-Null
Copy-Item (Join-Path $bin 'paramaxis.exe'), (Join-Path $bin 'paramaxis-cli.exe'), LICENSE-MIT, LICENSE-APACHE $stage
if ($Sign) { & "$PSScriptRoot\sign.ps1" (Join-Path $stage 'paramaxis.exe') (Join-Path $stage 'paramaxis-cli.exe') }

# The licence the installer shows, from LICENSE-MIT and LICENSE-APACHE, with
# their lines joined into paragraphs so that it fits the dialog.
function ConvertTo-Rtf([string] $Text) {
    $sb = [Text.StringBuilder]::new()
    foreach ($ch in $Text.ToCharArray()) {
        $c = [int] $ch
        if ($c -eq 0x5C -or $c -eq 0x7B -or $c -eq 0x7D) { [void] $sb.Append('\').Append($ch) }
        elseif ($c -gt 127) { [void] $sb.Append("\u$(if ($c -gt 32767) { $c - 65536 } else { $c })?") }
        else { [void] $sb.Append($ch) }
    }
    $sb.ToString()
}
$paragraphs = [Collections.Generic.List[string]]::new()
$paragraphs.Add('\b Paramaxis\b0')
$paragraphs.Add((ConvertTo-Rtf 'Paramaxis is under the MIT licence or the Apache licence, version 2.0, as you choose. Both follow.'))
foreach ($file in 'LICENSE-MIT', 'LICENSE-APACHE') {
    $first = $true
    foreach ($para in ((Get-Content -Raw $file) -split '\r?\n\s*\r?\n')) {
        $joined = (($para -split '\r?\n') | ForEach-Object { $_.Trim() } | Where-Object { $_ }) -join ' '
        if (-not $joined) { continue }
        $paragraphs.Add($(if ($first) { "\b $(ConvertTo-Rtf $joined)\b0" } else { ConvertTo-Rtf $joined }))
        $first = $false
    }
}
$licence = Join-Path $root "target\windows-package\licence-$Arch.rtf"
$rtf = '{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\fswiss\fcharset0 Tahoma;}}\viewkind4\uc1\pard\sa120\f0\fs16 ' +
    ($paragraphs -join "\par`r`n") + "\par`r`n}`r`n"
[IO.File]::WriteAllText($licence, $rtf, [Text.Encoding]::ASCII)

# An MSI version is numbers only, so 1.2.3-rc.1 is 1.2.3 there.
$msiVersion = ($version -split '-')[0]
$msi = Join-Path $out "paramaxis-$version-windows-$Arch.msi"
Invoke-Native 'wix build' {
    wix build (Join-Path $PSScriptRoot 'paramaxis.wxs') -arch $Arch `
        -ext WixToolset.UI.wixext -ext WixToolset.Util.wixext `
        -d "Version=$msiVersion" -d "BinDir=$stage" -d "IconPath=$(Join-Path $PSScriptRoot 'Paramaxis.ico')" `
        -d "LicenseRtf=$licence" -o $msi
}
Remove-Item -Force -ErrorAction SilentlyContinue ([IO.Path]::ChangeExtension($msi, '.wixpdb'))
if ($Sign) { & "$PSScriptRoot\sign.ps1" $msi }

$portable = Join-Path $root "target\windows-package\paramaxis-$version-windows-$Arch-portable"
Remove-Item -Recurse -Force $portable -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $portable | Out-Null
Copy-Item (Join-Path $stage '*.exe'), LICENSE-MIT, LICENSE-APACHE, README.md $portable
$zip = Join-Path $out "paramaxis-$version-windows-$Arch-portable.zip"
Remove-Item -Force $zip -ErrorAction SilentlyContinue
Compress-Archive -Path $portable -DestinationPath $zip
Get-Item $msi, $zip | Format-Table Name, Length

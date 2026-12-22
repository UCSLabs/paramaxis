# Builds Paramaxis for Windows and puts it in an installer, in target\windows.
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1
# Needs Rust and Inno Setup 6 (iscc on the path, or where it usually goes).
#
#   -BuildOnly   build the programs and stop
#   -SkipBuild   make the installer from what is already in target\release
#   -Sign        sign the programs, then the installer, with sign.ps1 beside this
# Without -Sign nothing is signed, and Windows warns that the publisher is unknown.
param([switch]$BuildOnly, [switch]$SkipBuild, [switch]$Sign)
$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Set-Location $root
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($BuildOnly -and ($SkipBuild -or $Sign)) { throw "-BuildOnly goes on its own" }

if (-not $SkipBuild) {
    cargo build --release --locked -p paramaxis -p paramaxis-mcp
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
if ($BuildOnly) { exit 0 }

if ($Sign) { & "$PSScriptRoot\sign.ps1" target\release\paramaxis.exe target\release\paramaxis-cli.exe }

$iscc = Get-Command iscc -ErrorAction SilentlyContinue
$iscc = if ($iscc) { $iscc.Source } else { "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" }
& $iscc "/DVersion=$version" "/DRoot=$root" "packaging\windows\paramaxis.iss"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$installer = "target\windows\paramaxis-$version-windows-x64.exe"
if ($Sign) { & "$PSScriptRoot\sign.ps1" $installer }
Write-Output $installer

# Builds Paramaxis for Windows and puts it in an installer, in target\windows.
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1
# Needs Rust and Inno Setup 6 (iscc on the path, or where it usually goes).
#
# It is not signed: Windows warns about it until it is signed with a code
# signing certificate. Give the path of one in SIGN_WITH, and its password in
# SIGN_PASSWORD, to sign the program and the installer with signtool.
$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Set-Location $root
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
cargo build --release -p paramaxis -p paramaxis-mcp
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

function Sign($file) {
    if ($env:SIGN_WITH) {
        signtool sign /f $env:SIGN_WITH /p $env:SIGN_PASSWORD /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 $file
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
}
Sign "target\release\paramaxis.exe"
Sign "target\release\paramaxis-cli.exe"

$iscc = Get-Command iscc -ErrorAction SilentlyContinue
$iscc = if ($iscc) { $iscc.Source } else { "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" }
& $iscc "/DVersion=$version" "/DRoot=$root" "packaging\windows\paramaxis.iss"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Sign "target\windows\Paramaxis-$version-setup.exe"
Write-Output "target\windows\Paramaxis-$version-setup.exe"

# Signs files with Azure Artifact Signing, and checks the signatures.
#   pwsh packaging/windows/sign.ps1 file.exe [another.exe ...]
# Needs AZURE_SIGNING_ENDPOINT (such as https://neu.codesigning.azure.net),
# AZURE_SIGNING_ACCOUNT and AZURE_CERT_PROFILE, the Azure CLI already signed in
# (az login; in CI, azure/login with OIDC), the .NET 8 runtime or later, and the
# x64 signtool from the Windows SDK.
# It stops with an error if any of that is missing: nothing is left unsigned
# without saying so.
param(
    [Parameter(Mandatory = $true, ValueFromRemainingArguments = $true)]
    [string[]] $Files
)
$ErrorActionPreference = 'Stop'

foreach ($name in 'AZURE_SIGNING_ENDPOINT', 'AZURE_SIGNING_ACCOUNT', 'AZURE_CERT_PROFILE') {
    if (-not [Environment]::GetEnvironmentVariable($name)) { throw "$name is not set: cannot sign" }
}
$Files = $Files | ForEach-Object { (Resolve-Path $_).Path }

$signtool = Get-Command signtool.exe -ErrorAction SilentlyContinue
$signtool = if ($signtool) { $signtool.Source } else {
    Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match '\\x64\\signtool\.exe$' } |
        Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
}
if (-not $signtool) { throw 'signtool.exe not found (install the Windows SDK)' }

function Invoke-SignTool([string[]] $Arguments) {
    & $signtool @Arguments
    if ($LASTEXITCODE -ne 0) { throw "signtool $($Arguments[0]) failed with exit code $LASTEXITCODE" }
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) "paramaxis-sign-$PID"
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
try {
    # The signing client is a pinned NuGet package, checked against this sha256
    # before it is opened: it runs inside signtool with the Azure session.
    # https://www.nuget.org/packages/Microsoft.ArtifactSigning.Client/1.0.146
    $clientVersion = '1.0.146'
    $clientSha256 = '7761e5d8f31e54b764da21d33cd8b0a2940e1b05526c7dfcb5e94b0431426f70'
    $pkg = Join-Path $tmp 'artifact-signing.zip'
    Invoke-WebRequest -Uri "https://www.nuget.org/api/v2/package/Microsoft.ArtifactSigning.Client/$clientVersion" -OutFile $pkg
    $actual = (Get-FileHash -Algorithm SHA256 -Path $pkg).Hash.ToLowerInvariant()
    if ($actual -ne $clientSha256) {
        throw "Microsoft.ArtifactSigning.Client $clientVersion has sha256 $actual, expected $clientSha256"
    }
    Expand-Archive -Path $pkg -DestinationPath (Join-Path $tmp 'client') -Force
    $dlib = Get-ChildItem -Path (Join-Path $tmp 'client') -Recurse -Filter Azure.CodeSigning.Dlib.dll |
        Where-Object { $_.FullName -match '\\x64\\' } | Select-Object -First 1
    if (-not $dlib) { throw 'Azure.CodeSigning.Dlib.dll not found in Microsoft.ArtifactSigning.Client' }

    # The client signs in through the Azure CLI's session alone: there is no
    # client secret.
    $metadata = Join-Path $tmp 'metadata.json'
    @{
        Endpoint               = $env:AZURE_SIGNING_ENDPOINT
        CodeSigningAccountName = $env:AZURE_SIGNING_ACCOUNT
        CertificateProfileName = $env:AZURE_CERT_PROFILE
        ExcludeCredentials     = @(
            'EnvironmentCredential', 'ManagedIdentityCredential', 'WorkloadIdentityCredential',
            'SharedTokenCacheCredential', 'VisualStudioCredential', 'VisualStudioCodeCredential',
            'AzurePowerShellCredential', 'AzureDeveloperCliCredential', 'InteractiveBrowserCredential'
        )
    } | ConvertTo-Json | Set-Content -Path $metadata -Encoding utf8

    Invoke-SignTool (@('sign', '/v', '/fd', 'SHA256', '/tr', 'http://timestamp.acs.microsoft.com', '/td', 'SHA256',
            '/d', 'Paramaxis', '/du', 'https://github.com/UCSLabs/paramaxis',
            '/dlib', $dlib.FullName, '/dmdf', $metadata) + $Files)
    Invoke-SignTool (@('verify', '/pa', '/v') + $Files)
}
finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}

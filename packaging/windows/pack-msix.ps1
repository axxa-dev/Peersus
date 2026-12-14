# Packs the Windows programs into one MSIX: the five programs, the logos and AppxManifest.xml with its values filled.
#
#   pack-msix.ps1 -Programs <folder with the .exe files> -Output <file.msix> -Build <number>
#                 [-Identity <name> -Publisher <CN=…> -PublisherDisplay <name>]
#                 [-Certificate <file.pfx> [-CertificatePassword <password>]]
# Without -Identity/-Publisher the package carries a test identity: it installs only where its signing certificate is
# trusted, and the Store refuses it. For the Store, pass the identity Partner Center reserved and leave it unsigned:
# the Store signs it. -Certificate signs it (signtool, SHA-256) for a machine that trusts that certificate.
param(
    [Parameter(Mandatory)] [string] $Programs,
    [Parameter(Mandatory)] [string] $Output,
    [Parameter(Mandatory)] [ValidateRange(0, 65535)] [int] $Build,
    [string] $Identity = 'Peersus.Test',
    [string] $Publisher = 'CN=Peersus Test',
    [string] $PublisherDisplay = 'Peersus',
    [string] $Certificate,
    [string] $CertificatePassword
)
$ErrorActionPreference = 'Stop'

$programNames = 'peersus.exe', 'peersus-ui.exe', 'peersus-wasm-host.exe', 'peersus-wasm-canvas-host.exe',
    'peersus-store-fetch.exe'
$here = $PSScriptRoot

# The newest Windows SDK's x64 tools; makeappx and signtool come with it.
$kit = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $kit) { throw 'makeappx.exe was not found: install the Windows SDK.' }
$tools = $kit.DirectoryName

$layout = Join-Path ([IO.Path]::GetTempPath()) ("peersus-msix-" + [guid]::NewGuid())
New-Item -ItemType Directory "$layout\Assets" | Out-Null
try {
    foreach ($name in $programNames) {
        $program = Join-Path $Programs $name
        if (-not (Test-Path -LiteralPath $program -PathType Leaf)) { throw "Missing program: $program" }
        Copy-Item -LiteralPath $program $layout
    }
    Copy-Item "$here\assets\*.png" "$layout\Assets"

    # XML-escaped, so a publisher such as `CN=A & B` stays one attribute value.
    $escape = { param($text) [Security.SecurityElement]::Escape($text) }
    $manifest = (Get-Content -Raw "$here\AppxManifest.xml").
        Replace('@IDENTITY@', (& $escape $Identity)).
        Replace('@PUBLISHER@', (& $escape $Publisher)).
        Replace('@PUBLISHER_DISPLAY@', (& $escape $PublisherDisplay)).
        Replace('@VERSION@', "0.1.$Build.0")
    [IO.File]::WriteAllText("$layout\AppxManifest.xml", $manifest, [Text.UTF8Encoding]::new($false))

    & "$tools\makeappx.exe" pack /o /h SHA256 /d $layout /p $Output
    if ($LASTEXITCODE -ne 0) { throw "makeappx failed ($LASTEXITCODE)" }
    if ($Certificate) {
        $password = if ($CertificatePassword) { @('/p', $CertificatePassword) } else { @() }
        & "$tools\signtool.exe" sign /fd SHA256 /f $Certificate @password $Output
        if ($LASTEXITCODE -ne 0) { throw "signtool failed ($LASTEXITCODE)" }
    }
} finally {
    Remove-Item -Recurse -Force $layout
}

<#
.SYNOPSIS
Builds Nitro Cam Companion and its installer.

.DESCRIPTION
Builds the release version with cargo and generates with NSIS the installer
dist\VRCamCompanion-Setup-<version>.exe, which installs the app in English,
Spanish or Japanese, adds the Windows firewall rules it needs and the virtual
camera (vrcam_camera.dll, which the same build leaves).

Looks for makensis.exe in this order: the MAKENSIS environment variable, the
PATH, the usual NSIS installation and the .tools folder of this directory.

.PARAMETER Publisher
Who publishes the app. It appears in the list of installed programs and in
the installer's data. Without it, those fields are left empty.

.PARAMETER SkipBuild
Does not build again: uses the executable and the library already in
target\release.

.PARAMETER DevTest
Builds the test variant of the installer, the one tools\dev\installer_test.py
uses: it does the same steps without asking for permissions or changing the
machine. It is not an installer to deliver.

.EXAMPLE
.\build.ps1 -Publisher "Name of the publisher"
#>
param(
    [string]$Publisher = "",
    [switch]$SkipBuild,
    [switch]$DevTest
)

$ErrorActionPreference = "Stop"
$installer = $PSScriptRoot
$companion = Split-Path $installer -Parent

function Find-MakeNsis {
    $candidates = @()
    if ($env:MAKENSIS) { $candidates += $env:MAKENSIS }
    $onPath = Get-Command makensis.exe -ErrorAction SilentlyContinue
    if ($onPath) { $candidates += $onPath.Source }
    $candidates += Join-Path ${env:ProgramFiles(x86)} "NSIS\makensis.exe"
    $local = Get-ChildItem -Path (Join-Path $installer ".tools") -Filter makensis.exe -Recurse -Depth 1 -ErrorAction SilentlyContinue |
        Sort-Object FullName -Descending | Select-Object -First 1
    if ($local) { $candidates += $local.FullName }
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
    }
    throw "makensis.exe was not found. Install NSIS 3 (for example: winget install -e --id NSIS.NSIS) or give its path in the MAKENSIS environment variable."
}

# The version is the one in Cargo.toml: the first `version = "..."` line of the file.
$manifest = Join-Path $companion "Cargo.toml"
$match = Select-String -LiteralPath $manifest -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $match) { throw "The version was not found in $manifest." }
$version = $match.Matches[0].Groups[1].Value
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "The version '$version' does not have the N.N.N form the installer needs." }

$makensis = Find-MakeNsis

if (-not $SkipBuild) {
    Write-Host "Building Nitro Cam Companion $version..."
    & cargo build --release --manifest-path $manifest --target-dir (Join-Path $companion "target")
    if ($LASTEXITCODE -ne 0) { throw "The build failed." }
}

$exe = Join-Path $companion "target\release\vrcam-companion.exe"
$camera = Join-Path $companion "target\release\vrcam_camera.dll"
$icon = Join-Path $companion "assets\vrcam-companion.ico"
foreach ($needed in @($exe, $camera, $icon)) {
    if (-not (Test-Path -LiteralPath $needed -PathType Leaf)) { throw "$needed is missing." }
}

$dist = Join-Path $installer "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$name = if ($DevTest) { "VRCamCompanion-Setup-$version-devtest.exe" } else { "VRCamCompanion-Setup-$version.exe" }
$output = Join-Path $dist $name

$arguments = @("/INPUTCHARSET", "UTF8", "/V2", "/DVERSION=$version", "/DEXE=$exe", "/DCAMERA=$camera", "/DICON=$icon", "/DOUTFILE=$output")
if ($Publisher) { $arguments += "/DPUBLISHER=$Publisher" }
if ($DevTest) { $arguments += "/DDEV_TEST=1" }
$arguments += Join-Path $installer "vrcam-companion.nsi"

Write-Host "Building the installer with $makensis..."
& $makensis @arguments
if ($LASTEXITCODE -ne 0) { throw "makensis ended with code $LASTEXITCODE." }

$hash = (Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash.ToLower()
$size = [math]::Round((Get-Item -LiteralPath $output).Length / 1KB)
Write-Host ""
Write-Host "Installer: $output ($size KB)"
Write-Host "SHA-256:   $hash"
if ($DevTest) {
    Write-Host "It is the test variant: it does not really install and is not for delivery."
} elseif (-not $Publisher) {
    Write-Host "Note: without -Publisher, the installer does not say who publishes the app."
}

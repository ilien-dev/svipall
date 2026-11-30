# Builds the Windows package of Svipall Desk with `nsh package --target windows`:
#   desk\.nsh\out\Svipall Desk\            the app (Svipall Desk.exe and nsh\app.json)
#   desk\.nsh\out\Svipall Desk.zip         the same, portable
#   desk\.nsh\out\Svipall Desk-setup.exe   per-user installer, when Inno Setup 6 is installed;
#                                          its Start menu shortcut carries the AppUserModelID
#                                          dev.illien.svipall.desk that Windows notifications need
#
#   .\desk\scripts\package-windows.ps1 [-TargetDir C:\t\desk-pkg]
#
# Needs the nsh CLI 0.7.1, Visual Studio Build Tools and, for the installer, Inno Setup 6
# (winget install JRSoftware.InnoSetup).
param([string]$TargetDir = 'C:\t\desk-pkg')
$ErrorActionPreference = 'Stop'

# The repository's .cargo/config.toml builds with target-cpu=native, which reaches NSH's runner in
# desk\.nsh\rust too. On rustc 1.99 that stops LLVM inside nsh-core ("Missing .seh_endepilogue"),
# and a binary built that way would only run on CPUs like this one. RUSTFLAGS replaces that
# section with the portable baseline svipall's own release uses.
$env:RUSTFLAGS = '-C target-cpu=x86-64-v2'
# A short target directory keeps nested build paths under Windows' MAX_PATH.
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = $TargetDir }

$desk = Split-Path -Parent $PSScriptRoot
Push-Location $desk
try {
    nsh package --target windows
    if ($LASTEXITCODE -ne 0) { throw "nsh package failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}
Get-ChildItem (Join-Path $desk '.nsh\out') -File | Select-Object Name, Length

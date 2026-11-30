# Install svipall on Windows.
#
#   irm https://raw.githubusercontent.com/illien-dev/svipall/main/install.ps1 | iex
#
# It downloads a release build, checks it against the published sha256, puts both binaries in a
# directory this user owns, and tells you what it touched. It never needs an administrator, never
# writes outside $Prefix and your own user PATH. Browser provisioning is managed by svipall.
#
# With arguments, run it as a file rather than through `iex`:
#   .\install.ps1 -Version v1.0.0 -Prefix C:\tools\svipall -Yes
#   .\install.ps1 -NoBrowser        # disable automatic browser provisioning
#   .\install.ps1 -Uninstall
#
# Windows PowerShell 5.1 and PowerShell 7 both work.

[CmdletBinding()]
param(
    [string]$Version = '',
    [string]$Prefix = "$env:LOCALAPPDATA\Programs\svipall",
    [string]$FromFile = '',
    [switch]$NoPath,
    [switch]$Yes,
    [switch]$Browser,
    [switch]$NoBrowser,
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'
$repo = 'illien-dev/svipall'
# GitHub serves TLS 1.2 only; Windows PowerShell 5.1 does not always default to it, and the
# failure is an unhelpful "could not create SSL/TLS secure channel".
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

function Say($msg) { Write-Host $msg }
function Die($msg) { Write-Host "svipall: $msg" -ForegroundColor Red; exit 1 }

function Runtime-Files($directory) {
    $manifestPath = Join-Path $directory 'windows-runtime.json'
    if (!(Test-Path -LiteralPath $manifestPath)) { return @() }
    $manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
    foreach ($entry in $manifest.files) {
        if ($entry.name -notmatch '^[A-Za-z0-9_]+\.dll$' -or $entry.sha256 -notmatch '^[A-Fa-f0-9]{64}$') {
            throw 'Invalid Windows runtime manifest'
        }
        $path = Join-Path $directory $entry.name
        if ((Test-Path -LiteralPath $path) -and (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -eq $entry.sha256) {
            $path
        } elseif (!$Uninstall) { throw "Runtime file missing or changed: $($entry.name)" }
    }
}

# A running svipall-mcp.exe keeps its image, and the DLLs it loaded, locked against writing but not
# against renaming. Move the old file aside and write the new one in its place, so an update never
# asks anyone to close a harness: each session keeps the old build until it restarts.
function Install-File($source, $destination) {
    if (Test-Path -LiteralPath $destination) {
        try { Copy-Item -LiteralPath $source -Destination $destination -Force -ErrorAction Stop; return } catch {}
        $aside = "$destination." + [Guid]::NewGuid().ToString('N').Substring(0, 8) + '.old'
        Move-Item -LiteralPath $destination -Destination $aside
        try { Copy-Item -LiteralPath $source -Destination $destination -Force -ErrorAction Stop }
        catch { Move-Item -LiteralPath $aside -Destination $destination; throw }
    } else {
        Copy-Item -LiteralPath $source -Destination $destination -Force
    }
}

# What an earlier update moved aside, once nothing holds it any more.
function Remove-Aside($directory) {
    if (!(Test-Path -LiteralPath $directory)) { return }
    Get-ChildItem -LiteralPath $directory -File -Filter '*.old' |
        Where-Object { $_.Name -match '^[A-Za-z0-9_-]+\.(exe|dll)\.[a-f0-9]{8}\.old$' } |
        ForEach-Object { try { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction Stop } catch {} }
}

if ($Uninstall) {
    Remove-Aside $Prefix
    $removed = $false
    foreach ($runtime in (Runtime-Files $Prefix)) { Remove-Item -LiteralPath $runtime -Force }
    $manifestPath = Join-Path $Prefix 'windows-runtime.json'
    if (Test-Path -LiteralPath $manifestPath) { Remove-Item -LiteralPath $manifestPath -Force }
    foreach ($b in 'svipall.exe', 'svipall-mcp.exe') {
        $p = Join-Path $Prefix $b
        if (Test-Path -LiteralPath $p) { Remove-Item -LiteralPath $p -Force; Say "removed $p"; $removed = $true }
    }
    if (-not $removed) { Say "nothing to remove in $Prefix" }
    Say ''
    Say 'Left alone on purpose: ~\.svipall (profiles, cache, learned tiers, any browser it'
    Say 'downloaded) and the PATH entry. Remove them by hand if you want to.'
    exit 0
}

# ---- platform --------------------------------------------------------------------------------
$arch = $env:PROCESSOR_ARCHITECTURE
if ($env:PROCESSOR_ARCHITEW6432) { $arch = $env:PROCESSOR_ARCHITEW6432 }
if ($arch -ne 'AMD64') {
    Say "svipall: no release build for Windows $arch."
    Say 'Only Windows x86-64 is published. On arm64, x64 emulation runs it but nothing here'
    Say 'installs that for you; the container image is the supported route:'
    Say "  docker pull ghcr.io/$repo`:latest"
    exit 1
}
$target = 'x86_64-pc-windows-msvc'

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("svipall-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
try {
    # ---- get the archive ---------------------------------------------------------------------
    if ($FromFile) {
        if (-not (Test-Path -LiteralPath $FromFile)) { Die "$FromFile does not exist" }
        $archive = (Resolve-Path -LiteralPath $FromFile).Path
        Say "installing from $archive"
    } else {
        if (-not $Version) {
            Say "looking up the latest release of $repo"
            try {
                $latest = Invoke-RestMethod -UseBasicParsing -Uri "https://api.github.com/repos/$repo/releases/latest"
                $Version = $latest.tag_name
            } catch {
                # /releases/latest only ever names a stable release. Before the first one exists
                # there is nothing there at all, which would leave this script unable to install
                # the project for exactly as long as it is in pre-release. Fall back to the newest
                # release of any kind - and say which one it is, rather than installing a
                # pre-release quietly.
                try {
                    $any = Invoke-RestMethod -UseBasicParsing -Uri "https://api.github.com/repos/$repo/releases?per_page=1"
                    $Version = @($any)[0].tag_name
                } catch { $Version = '' }
                if (-not $Version) { Die "could not read any release; pass -Version vX.Y.Z" }
                Say "no stable release yet; using the pre-release $Version"
            }
        }
        $num = $Version -replace '^v', ''

        # Ask before downloading or replacing a binary already shared by one or more harnesses.
        # A copy outside this prefix belongs to another channel and must not be shadowed on PATH.
        $existing = Join-Path $Prefix 'svipall.exe'
        if (-not (Test-Path -LiteralPath $existing)) {
            $found = Get-Command svipall -ErrorAction SilentlyContinue
            if ($found) {
                Die "Svipall is already installed at $($found.Source), outside $Prefix. Update it through its existing channel instead of creating a second installation."
            }
        } else {
            $installedVersion = ''
            try {
                $installedVersion = ((& $existing --version | Out-String) | ConvertFrom-Json).version
            } catch {}
            if ($installedVersion) {
                Say "Svipall is already installed: current version $installedVersion; latest version $num."
            } else {
                Say "Svipall is already installed at $existing; its current version could not be read."
            }
            if ($installedVersion -ne $num) {
                Say 'Updating replaces the user-owned svipall and svipall-mcp binaries used by all harnesses; ~\.svipall and its data stay unchanged.'
                if (-not $Yes) {
                    $answer = Read-Host "Update the shared installation to $num? [y/N]"
                    if ($answer -notmatch '^[yY]([eE][sS])?$') {
                        Say "Kept the current version $(if ($installedVersion) {$installedVersion} else {'unknown'}); nothing was downloaded or changed."
                        exit 0
                    }
                }
            }
        }

        $name = "svipall-$num-$target.zip"
        $base = "https://github.com/$repo/releases/download/$Version"
        $archive = Join-Path $tmp $name
        Say "downloading $name"
        try { Invoke-WebRequest -UseBasicParsing -Uri "$base/$name" -OutFile $archive }
        catch { Die "could not download $base/$name" }

        # Verified, or the reason it could not be. A silent skip here is how a corrupted or
        # swapped download becomes a binary somebody runs.
        $sums = Join-Path $tmp 'sha256sums.txt'
        try {
            Invoke-WebRequest -UseBasicParsing -Uri "$base/sha256sums.txt" -OutFile $sums
            $want = (Select-String -LiteralPath $sums -Pattern ([Regex]::Escape($name) + '$') |
                     Select-Object -First 1).Line -split '\s+' | Select-Object -First 1
            $got = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLower()
            if (-not $want) {
                Write-Host "svipall: warning: $name is not listed in sha256sums.txt; not verified" -ForegroundColor Yellow
            } elseif ($want.ToLower() -ne $got) {
                Die "checksum mismatch for $name (expected $want, got $got) - not installing"
            } else {
                Say 'checksum ok'
            }
        } catch {
            Write-Host 'svipall: warning: sha256sums.txt could not be downloaded, so the archive was not verified' -ForegroundColor Yellow
        }
    }

    # ---- install -----------------------------------------------------------------------------
    $unpack = Join-Path $tmp 'unpack'
    New-Item -ItemType Directory -Force -Path $unpack | Out-Null
    # Unblock first: a .zip that came through a browser carries the mark of the web, and every
    # file expanded out of it inherits it.
    try { Unblock-File -LiteralPath $archive -ErrorAction SilentlyContinue } catch {}
    Expand-Archive -LiteralPath $archive -DestinationPath $unpack -Force
    New-Item -ItemType Directory -Force -Path $Prefix | Out-Null
    Remove-Aside $Prefix
    foreach ($runtime in (Runtime-Files $unpack)) { Install-File $runtime (Join-Path $Prefix (Split-Path -Leaf $runtime)) }
    $manifestPath = Join-Path $unpack 'windows-runtime.json'
    if (Test-Path -LiteralPath $manifestPath) { Copy-Item -LiteralPath $manifestPath -Destination $Prefix -Force }
    foreach ($b in 'svipall.exe', 'svipall-mcp.exe') {
        $src = Join-Path $unpack $b
        if (-not (Test-Path -LiteralPath $src)) { Die "$b is missing from the archive" }
        Install-File $src (Join-Path $Prefix $b)
    }
    Say "installed svipall.exe and svipall-mcp.exe in $Prefix"

    # ---- PATH --------------------------------------------------------------------------------
    $onPath = ($env:PATH -split ';') -contains $Prefix
    if (-not $onPath -and -not $NoPath) {
        # The user's own PATH, never the machine's: this script does not need and does not want
        # an administrator.
        $userPath = [Environment]::GetEnvironmentVariable('PATH', 'User')
        if (-not $userPath) { $userPath = '' }
        if (($userPath -split ';') -contains $Prefix) {
            Say "your user PATH already contains $Prefix"
        } else {
            $new = if ($userPath.TrimEnd(';')) { $userPath.TrimEnd(';') + ';' + $Prefix } else { $Prefix }
            [Environment]::SetEnvironmentVariable('PATH', $new, 'User')
            Say "added $Prefix to your user PATH"
        }
        # So the rest of this script, and this shell, can already see it.
        $env:PATH = "$env:PATH;$Prefix"
    }

    # ---- check -------------------------------------------------------------------------------
    $exe = Join-Path $Prefix 'svipall.exe'
    Say ''
    & $exe --version
    if ($LASTEXITCODE -ne 0) { Die 'the installed binary does not run' }
    Say ''
    # Windows PowerShell 5.1 turns redirected native stderr into ErrorRecords. A diagnostic
    # warning must not abort installation under the script's Stop preference.
    $savedPreference = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        $report = & $exe doctor 2>$null
    } finally { $ErrorActionPreference = $savedPreference }
    $report | Write-Host

    if ($NoBrowser) {
        & $exe config set browser_auto_install=false
        if ($LASTEXITCODE -ne 0) { Die 'could not disable automatic browser provisioning' }
    } elseif ($Browser) {
        & $exe browser install
        if ($LASTEXITCODE -ne 0) { Die 'browser installation failed' }
    } elseif ($report -match '"code":\s*"no_browser"') {
        Say 'svipall will provision a managed browser automatically on first startup.'
    }

    Say ''
    Say 'Done. Next:'
    if (-not $onPath -and -not $NoPath) {
        Say '  open a new terminal so svipall is on your PATH'
    }
    Say '  svipall fetch https://example.com                    # use the CLI directly'
    Say '  or choose CLI + Skill / MCP + Skill for your agent:'
    Say "  https://github.com/$repo/blob/main/docs/install.md"
    Say ''
    Say 'In Claude Code, the plugin is the MCP + Skill shortcut:'
    Say "  /plugin marketplace add $repo"
    Say '  /plugin install svipall@svipall'
} finally {
    $resolvedTmp = [IO.Path]::GetFullPath($tmp)
    $tempRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\') + '\'
    if (!$resolvedTmp.StartsWith($tempRoot, [StringComparison]::OrdinalIgnoreCase) -or
        [IO.Path]::GetFileName($resolvedTmp) -notmatch '^svipall-[a-f0-9]{32}$') { throw 'Unexpected installer temporary path' }
    Remove-Item -LiteralPath $resolvedTmp -Recurse -Force -ErrorAction SilentlyContinue
}

# Copy the canonical skill into the Claude Code plugin.
#
# `skill/SKILL.md` is the one that exists: it is what the release tarball ships, and what the
# binary's own conformance test reads. The plugin needs its own copy because a plugin carries its
# skills inside itself, and a test asserts the two are byte-identical. This is what makes them so.
#
# Not a symlink: it would not survive a Windows checkout, and the tarball would ship a link.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$src = Join-Path $root 'skill/SKILL.md'
$dst = Join-Path $root 'plugins/svipall/skills/svipall/SKILL.md'
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dst) | Out-Null
Copy-Item -LiteralPath $src -Destination $dst -Force
Write-Host "synced $src -> $dst"

$updateSrc = Join-Path $root 'skills/svipall-update/SKILL.md'
$updateDst = Join-Path $root 'plugins/svipall/skills/update/SKILL.md'
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $updateDst) | Out-Null
$text = Get-Content -LiteralPath $updateSrc -Raw
$text = $text -replace '(?m)^name: svipall-update$', 'name: update'
$text = $text -replace 'Use when the user asks', 'Use when the user runs /svipall:update or asks'
[IO.File]::WriteAllText($updateDst, $text, (New-Object Text.UTF8Encoding($false)))
Write-Host "synced $updateSrc -> $updateDst"

# `svipall setup` installs these from the binary itself, so the crate carries copies: a published
# crate cannot reach the repository root. A test in crates/svipall/tests/setup.rs holds them equal.
$assets = Join-Path $root 'crates/svipall/assets'
foreach ($pair in @(
    @($src, 'skill/SKILL.md'),
    @($updateSrc, 'svipall-update/SKILL.md'),
    @((Join-Path $root 'integrations/opencode/commands/svipall-update.md'), 'opencode/svipall-update.md')
)) {
    $to = Join-Path $assets $pair[1]
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $to) | Out-Null
    Copy-Item -LiteralPath $pair[0] -Destination $to -Force
}
Write-Host "synced the skills embedded by svipall setup -> $assets"

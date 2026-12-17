param(
    [string]$Path = $PSScriptRoot
)

# Enforces the standard bilingual language switcher on line 1 of every
# docs/user-guide/*.md file. The standard line is the M50 blockquote form,
# identical in both directions of a pair:
#
#   > [English](./NAME.en.md) <middot> [Chinese](./NAME.md)
#
# where NAME is the pair basename. The script is intentionally pure ASCII:
# the middot and the Chinese label are built from code points so that the
# comparison cannot be corrupted by any PowerShell script-encoding default.
# The standard string is matched case-exactly (-cne / -cnotmatch): PowerShell's
# plain -ne / -notmatch are case-insensitive and would accept a case variant
# such as '> [english](...)' or a wrong-case path component.
#
# Exits 0 when every file conforms, 1 otherwise (one line per violation).

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$OutputEncoding = [Text.UTF8Encoding]::new($false)

$dir = (Resolve-Path $Path).Path

$middot   = [string][char]0x00B7
$zhLabel  = -join ([char[]](0x4E2D, 0x6587))   # Chinese

$files = @(Get-ChildItem -LiteralPath $dir -Filter '*.md' | Where-Object { -not $_.PSIsContainer })
$violations = [System.Collections.Generic.List[string]]::new()
$checked = 0
$pairs = 0

foreach ($file in $files) {
    $base = $file.Name
    if ($base -like '*.en.md') {
        $en = $base
        $zh = $base.Substring(0, $base.Length - 6) + '.md'
    }
    elseif ($base -like '*.md') {
        $zh = $base
        $en = $base.Substring(0, $base.Length - 3) + '.en.md'
        $pairs++
    }
    else {
        $violations.Add("$base : not a .md file")
        continue
    }

    $expected = "> [English](./$en) $middot [$zhLabel](./$zh)"
    $lines = @(Get-Content -LiteralPath $file.FullName -Encoding UTF8)
    $checked++

    if ($lines.Count -lt 3) {
        $violations.Add("$base : fewer than 3 lines")
        continue
    }
    # All three comparisons use the case-sensitive operators (-cne / -cnotmatch):
    # PowerShell's -ne/-notmatch are case-insensitive, which would let a
    # case-variant switcher line such as '> [english](...)' or a wrong-case
    # path component pass. The standard string is case-exact.
    if ($lines[0] -cne $expected) {
        $violations.Add("$base : line1 is '$($lines[0])' but standard is '$expected'")
    }
    if ($lines[1] -cne '') {
        $violations.Add("$base : line2 is not blank ('$($lines[1])')")
    }
    if ($lines[2] -cnotmatch '^# ') {
        $violations.Add("$base : line3 is not an H1 ('$($lines[2])')")
    }
    if (-not (Test-Path -LiteralPath (Join-Path $dir $en))) {
        $violations.Add("$base : missing sibling $en")
    }
    if (-not (Test-Path -LiteralPath (Join-Path $dir $zh))) {
        $violations.Add("$base : missing sibling $zh")
    }
}

if ($violations.Count -gt 0) {
    foreach ($v in $violations) { Write-Output "VIOLATION: $v" }
    Write-Output ("FAILED: {0} violation(s) across {1} files / {2} pairs" -f $violations.Count, $checked, $pairs)
    exit 1
}

Write-Output ("OK: {0} files checked across {1} pairs, all conform to the standard switcher line" -f $checked, $pairs)
exit 0

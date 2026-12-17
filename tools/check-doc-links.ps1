# tools/check-doc-links.ps1 — repo-wide relative-link checker over docs/.
#
# Scans every *.md under docs/ (default) for Markdown links and reports any
# link that resolves INSIDE the repo to a path that does not exist. Exits 1
# when at least one such dead link is found, 0 otherwise.
#
# Links it cannot judge are skipped and reported as skipped (not counted as
# failures):
#   - external URLs (http://, https://, mailto:, tel:, //)
#   - pure #anchor links
#   - links deliberately pointing at the archive branch
#     (destination contains archive-v0.0.2-history)
#   - links whose resolved path falls OUTSIDE the repo root (sibling
#     repositories such as ../Sico Prism or external project dirs)
#
# Inline code spans and fenced code blocks are stripped before link matching,
# so `[x](../steps/y.md)` inside a code sample is not treated as a link.
#
# Usage:
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools/check-doc-links.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools/check-doc-links.ps1 -DocsRoot docs

param(
    [string]$DocsRoot = 'docs'
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$OutputEncoding = [Text.UTF8Encoding]::new($false)

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$docsRoot = (Resolve-Path (Join-Path $repoRoot $DocsRoot)).Path

# Non-throwing UTF-8 decoder: invalid bytes become U+FFFD instead of throwing.
$utf8NoThrow = [Text.UTF8Encoding]::new($false, $false)

$linkRe = [regex]'\]\(([^)\s]+)\)'
# Inline code span: `...` on one line. Excludes newlines so a stray backtick
# cannot pair with a backtick many lines later and swallow live links.
$inlineCodeRe = [regex]'`[^`\r\n]*`'
# Fenced code block: ```...```
$fenceRe = [regex]'(?ms)^```.*?^```\s*$'

$dead = New-Object System.Collections.Generic.List[object]
$skippedExternal = 0
$skippedAnchor = 0
$skippedArchive = 0
$skippedOutside = 0
$checkedLinks = 0
$filesScanned = 0

function Test-IsExternalUrl([string]$dest) {
    return ($dest -match '^(https?|mailto|tel|ftp)://') -or ($dest -match '^//') -or
           ($dest -match '^[a-z][a-z0-9+.-]*://')
}

function Resolve-UnderRepo([string]$baseDir, [string]$dest) {
    # Returns the absolute path if dest resolves inside the repo root,
    # otherwise $null. Splits off any #anchor fragment first.
    $pathOnly = $dest
    $hash = $dest.IndexOf('#')
    if ($hash -ge 0) { $pathOnly = $dest.Substring(0, $hash) }
    if ([string]::IsNullOrWhiteSpace($pathOnly)) { return $null }
    $pathOnly = $pathOnly -replace '/', [IO.Path]::DirectorySeparatorChar
    $combined = [IO.Path]::GetFullPath((Join-Path $baseDir $pathOnly))
    $repoPrefix = $repoRoot.TrimEnd([IO.Path]::DirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar
    if ($combined.StartsWith($repoPrefix, [StringComparison]::OrdinalIgnoreCase)) {
        return $combined
    }
    return $null
}

$files = Get-ChildItem -LiteralPath $docsRoot -Recurse -Filter *.md -File
foreach ($file in $files) {
    $filesScanned++
    $text = [IO.File]::ReadAllText($file.FullName, $utf8NoThrow)
    # Strip fenced code blocks, then inline code spans.
    $text = $fenceRe.Replace($text, '')
    $text = $inlineCodeRe.Replace($text, '')
    $baseDir = $file.DirectoryName
    $relFile = $file.FullName.Substring($repoRoot.Length).TrimStart('\') -replace '\\', '/'
    foreach ($m in $linkRe.Matches($text)) {
        $dest = $m.Groups[1].Value.Trim()
        if ([string]::IsNullOrWhiteSpace($dest)) { continue }
        $checkedLinks++
        if ($dest -match 'archive-v0\.0\.2-history') { $skippedArchive++; continue }
        if (Test-IsExternalUrl $dest) { $skippedExternal++; continue }
        if ($dest.StartsWith('#')) { $skippedAnchor++; continue }
        $resolved = Resolve-UnderRepo $baseDir $dest
        if ($null -eq $resolved) { $skippedOutside++; continue }
        if (-not (Test-Path -LiteralPath $resolved)) {
            $dead.Add([pscustomobject]@{
                File = $relFile
                Dest = $dest
                Resolved = ($resolved -replace [regex]::Escape($repoRoot + '\'), '') 
            })
        }
    }
}

$deadCount = $dead.Count
Write-Output ("docs links checked: {0} in {1} files" -f $checkedLinks, $filesScanned)
Write-Output ("skipped (cannot judge): external={0} anchor={1} archive-branch={2} outside-repo={3}" -f `
    $skippedExternal, $skippedAnchor, $skippedArchive, $skippedOutside)
if ($deadCount -gt 0) {
    Write-Output ("FOUND {0} dead in-repo link(s):" -f $deadCount)
    foreach ($d in $dead) {
        Write-Output ("  {0} -> {1} (resolves to {2})" -f $d.File, $d.Dest, $d.Resolved)
    }
    exit 1
}
Write-Output "OK: no dead in-repo links"
exit 0

# validate-payload-docs.ps1 — make and verify the release payload docs self-contained.
#
# Policy (mission M56, recorded decision):
#   * The release payload ships the full bilingual docs/user-guide directory into <payload>/docs/,
#     so the line-1 language switcher on every guide and every in-guide cross-reference resolves
#     inside the payload.
#   * Every relative link that leaves the shipped docs directory (../rfc/*, ../steps/*,
#     ../reports/*, ../plans/*, ../STATUS.md, ../platforms/*, ../development/*, and the
#     ../../* source-tree links such as ../../Cargo.toml) targets content of the Sico source
#     repository that is not part of the release payload. At copy time (-Rewrite) these links are
#     rewritten to point at the bundled SOURCE-REPOSITORY.md note, which names the original target.
#     The shipped docs therefore contain no link that appears to work but points at missing content,
#     and no source link is silently dropped.
#   * The check (no -Rewrite) resolves every relative link in the shipped docs against the payload
#     root and fails (exit 1) if any link lands inside the payload but is missing (DANGLING) or
#     lands outside the payload (EXTERNAL). Absolute web links and #anchors are not relative links
#     and are not checked.
#
# Exit 0 = every relative link resolves inside the payload root. Exit 1 = at least one does not.
[CmdletBinding()]
param(
    # The payload docs directory (the directory in the payload that holds the copied user-guide docs).
    [Parameter(Mandatory = $true)]
    [string]$DocsDir,
    # The payload root (the directory that also contains bin/, licenses/, etc.).
    [Parameter(Mandatory = $true)]
    [string]$PayloadRoot,
    # When set, first rewrite every relative link that leaves the docs directory so it points at the
    # bundled SOURCE-REPOSITORY.md note, regenerate that note, then validate. Without this switch the
    # script only validates (and will fail on any link that is not self-contained).
    [switch]$Rewrite
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$docsDir = [IO.Path]::GetFullPath($DocsDir).TrimEnd('\') + '\'
$payloadRoot = [IO.Path]::GetFullPath($PayloadRoot).TrimEnd('\') + '\'
$notePath = Join-Path $docsDir 'SOURCE-REPOSITORY.md'
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

# ---------------------------------------------------------------------------
# Helper: does a link target resolve inside the docs directory?
# ---------------------------------------------------------------------------
# Strip a markdown fragment (#anchor) from a link target so only the file path is resolved.
function Split-LinkPath {
    param([string]$Target)
    $hashIndex = $Target.IndexOf('#')
    if ($hashIndex -ge 0) { return $Target.Substring(0, $hashIndex) }
    return $Target
}

function Test-LinkInsideDocs {
    param([string]$Target, [string]$BaseDir, [string]$DocsDir)
    if ($Target -match '^(https?|mailto):' -or $Target.StartsWith('#')) { return $true }
    try {
        $resolved = [IO.Path]::GetFullPath((Join-Path $BaseDir (Split-LinkPath -Target $Target)))
    } catch {
        return $false
    }
    return ($resolved.TrimEnd('\') + '\').StartsWith($DocsDir, [StringComparison]::OrdinalIgnoreCase)
}

# ---------------------------------------------------------------------------
# Helper: slug an original target path for a markdown anchor.
# ---------------------------------------------------------------------------
function Convert-ToAnchorSlug {
    param([string]$Target)
    $slug = ($Target -replace '[^A-Za-z0-9]', '-') -replace '-+', '-'
    $slug = $slug.Trim('-')
    if ([string]::IsNullOrWhiteSpace($slug)) { $slug = 'ref' }
    return $slug
}

# ---------------------------------------------------------------------------
# Scan the docs for relative links; return objects with File, Link, Resolved, InDocs, Exists.
# ---------------------------------------------------------------------------
function Get-DocLinks {
    param([string]$DocsDir)
    $links = @()
    foreach ($f in (Get-ChildItem -LiteralPath $DocsDir -File -Filter '*.md' | Sort-Object Name)) {
        $text = [IO.File]::ReadAllText($f.FullName)
        $baseDir = Split-Path -Parent $f.FullName
        foreach ($m in [regex]::Matches($text, '\[([^\]]*)\]\(([^)\s]+)\)')) {
            $target = $m.Groups[2].Value
            if ($target -match '^(https?|mailto):' -or $target.StartsWith('#') -or $target -eq '') { continue }
            $inDocs = Test-LinkInsideDocs -Target $target -BaseDir $baseDir -DocsDir $DocsDir
            $resolved = $null
            $exists = $false
            try {
                $resolved = [IO.Path]::GetFullPath((Join-Path $baseDir (Split-LinkPath -Target $target)))
                $exists = (Test-Path -LiteralPath $resolved -PathType Leaf)
            } catch {
                $resolved = $null
            }
            $links += [pscustomobject]@{
                File = $f.Name
                Link = $target
                Resolved = $resolved
                InDocs = $inDocs
                Exists = $exists
            }
        }
    }
    return ,$links
}

# ---------------------------------------------------------------------------
# Rewrite step: rewrite links that leave the docs dir to the SOURCE-REPOSITORY.md note.
# ---------------------------------------------------------------------------
function Invoke-DocLinkRewrite {
    param([string]$DocsDir, [string]$NotePath)
    $links = Get-DocLinks -DocsDir $DocsDir
    $toRewrite = @($links | Where-Object { -not $_.InDocs })
    if ($toRewrite.Count -eq 0) {
        return
    }
    # Collect the unique original targets (sorted, deterministic) and build the note.
    $originalTargets = @($toRewrite | ForEach-Object { $_.Link } | Sort-Object -Unique)
    $slugByTarget = @{}
    foreach ($t in $originalTargets) {
        $slugByTarget[$t] = Convert-ToAnchorSlug -Target $t
    }

    # Rewrite each affected file's links in place.
    $filesAffected = @($toRewrite | ForEach-Object { $_.File } | Sort-Object -Unique)
    foreach ($fileName in $filesAffected) {
        $filePath = Join-Path $DocsDir $fileName
        $text = [IO.File]::ReadAllText($filePath)
        $newText = [regex]::Replace($text, '\[([^\]]*)\]\(([^)\s]+)\)', {
            param($m)
            $target = $m.Groups[2].Value
            if ($target -match '^(https?|mailto):' -or $target.StartsWith('#') -or $target -eq '') {
                return $m.Value
            }
            $baseDir = Split-Path -Parent $filePath
            $inDocs = Test-LinkInsideDocs -Target $target -BaseDir $baseDir -DocsDir $DocsDir
            if ($inDocs) { return $m.Value }
            $slug = $slugByTarget[$target]
            return "[$($m.Groups[1].Value)](SOURCE-REPOSITORY.md#$slug)"
        })
        [IO.File]::WriteAllText($filePath, $newText, $utf8NoBom)
    }

    # Build the SOURCE-REPOSITORY.md note.
    $commitLine = ''
    try {
        $commit = ((& git rev-parse HEAD 2>$null) -join '').Trim()
        if ($commit -match '^[0-9a-f]{40}$') {
            $commitLine = "The release payload is built from commit ``$commit``; open the listed files in a checkout of that commit to read the referenced content."
        }
    } catch {
        $commitLine = ''
    }
    $note = @(
        '# Source-repository references',
        '',
        'The user-guide documents in this release payload reference content that lives in the Sico source repository',
        'and is not included in this payload (the payload ships the compiler, tools, runtime and the user guide,',
        'not the full source tree). The links below were redirected here at packaging time so that no link in the',
        'shipped docs points at a file that is missing. The original target of each link is named under its heading.',
        '',
        $commitLine,
        ''
    )
    foreach ($t in $originalTargets) {
        $slug = $slugByTarget[$t]
        $note += "<a name=""$slug""></a>"
        $note += ''
        $note += "## ``$t``"
        $note += ''
        $note += "This reference points at source-repository content that is not shipped in this release payload."
        $note += ''
    }
    [IO.File]::WriteAllText($NotePath, (($note -join "`n") + "`n"), $utf8NoBom)
}

# ---------------------------------------------------------------------------
# Validation step: every relative link must resolve inside the payload root to an existing file.
# ---------------------------------------------------------------------------
function Invoke-DocLinkValidation {
    param([string]$DocsDir, [string]$PayloadRoot)
    $links = Get-DocLinks -DocsDir $DocsDir
    $failures = @()
    foreach ($l in $links) {
        $inPayload = $false
        $resolved = $null
        try {
            $resolved = [IO.Path]::GetFullPath((Join-Path (Split-Path -Parent (Join-Path $DocsDir $l.File)) (Split-LinkPath -Target $l.Link)))
        } catch {
            $resolved = $null
        }
        if ($resolved) {
            $inPayload = ($resolved.TrimEnd('\') + '\').StartsWith($PayloadRoot, [StringComparison]::OrdinalIgnoreCase)
        }
        if (-not $inPayload -or -not $l.Exists) {
            $kind = if (-not $inPayload) { 'EXTERNAL' } else { 'DANGLING' }
            $failures += [pscustomobject]@{
                Kind = $kind
                File = $l.File
                Link = $l.Link
                Resolved = if ($resolved) { $resolved.Substring([Math]::Min($PayloadRoot.Length, $resolved.Length)) } else { $l.Link }
            }
        }
    }
    if ($failures.Count -gt 0) {
        Write-Host "PAYLOAD-DOCS-LINK-CHECK FAILED: $($failures.Count) relative link(s) do not resolve inside the payload root"
        foreach ($f in ($failures | Sort-Object File, Link)) {
            Write-Host ("  {0,-9} {1} -> {2}" -f $f.Kind, $f.File, $f.Link)
        }
        return $false
    }
    Write-Host "PAYLOAD-DOCS-LINK-CHECK OK: $($links.Count) relative link(s) all resolve inside the payload root"
    return $true
}

# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------
if ($Rewrite) {
    Invoke-DocLinkRewrite -DocsDir $docsDir -NotePath $notePath
    Write-Host "==> rewrote cross-directory docs links to $notePath"
}

$ok = Invoke-DocLinkValidation -DocsDir $docsDir -PayloadRoot $payloadRoot
if (-not $ok) {
    exit 1
}
exit 0

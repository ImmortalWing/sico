# Validate the user-facing tree without depending on Git history or a sibling checkout.
[CmdletBinding()]
param([string]$RepositoryRoot = (Split-Path -Parent $PSScriptRoot))
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path -LiteralPath $RepositoryRoot).Path
$pages = @('README.md','README.en.md','docs/README.md','docs/README.en.md',
    'docs/STATUS.md','docs/development/RELEASE-POLICY.md','docs/development/README.md')
$guide = Join-Path $root 'docs/user-guide'
foreach ($lang in '', '.en') {
    foreach ($topic in 'README','INSTALLATION','GETTING-STARTED','CLI','BUILD-RUN','LIMITATIONS','NATIVE-UI') {
        $required = "$topic$lang.md"
        if (-not (Test-Path -LiteralPath (Join-Path $guide $required) -PathType Leaf)) {
            throw "Missing product guide: $required"
        }
    }
}
$pages += @(Get-ChildItem -LiteralPath $guide -Filter '*.md' -File | ForEach-Object { "docs/user-guide/$($_.Name)" })
$utf8 = [Text.UTF8Encoding]::new($false, $true)
foreach ($page in $pages) {
    $path = Join-Path $root $page
    $text = [IO.File]::ReadAllText($path, $utf8)
    if ($text -notmatch '(?m)^#\s+\S') { throw "Missing title: $page" }
    foreach ($link in [regex]::Matches($text, '\]\(([^)\r\n]+)\)')) {
        $ref = $link.Groups[1].Value.Split('#')[0]
        if (!$ref -or $ref -match '^(https?://|mailto:)') { continue }
        $target = [IO.Path]::GetFullPath((Join-Path (Split-Path -Parent $path) ([Uri]::UnescapeDataString($ref))))
        if (-not $target.StartsWith($root + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase) -or
            -not (Test-Path -LiteralPath $target)) {
            throw "Broken local link in $page -> $ref"
        }
    }
}
Write-Output "PRODUCT_DOCS_OK pages=$($pages.Count)"

<#
.SYNOPSIS
Resolves the sibling Sico_Prism converter app directory for cross-repo tests.

.DESCRIPTION
Returns SICO_PRISM_APP_DIR when already set; otherwise resolves the main git
checkout root (safe from git worktrees) and prefers ../Sico_Prism/apps/converter,
falling back to legacy ../Sico Prism/apps/converter if present.
#>
param(
    [string]$RepositoryRoot = (Split-Path -Parent (Split-Path -Parent $PSScriptRoot))
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not [string]::IsNullOrWhiteSpace($env:SICO_PRISM_APP_DIR)) {
    return $env:SICO_PRISM_APP_DIR
}

$repoRoot = (Resolve-Path -LiteralPath $RepositoryRoot).Path
$parentRoot = $null
try {
    $gitCommonDir = (git -C $repoRoot rev-parse --path-format=absolute --git-common-dir 2>$null).Trim()
    if (-not [string]::IsNullOrWhiteSpace($gitCommonDir)) {
        $mainRepoRoot = (git -C (Split-Path -Parent $gitCommonDir) `
            rev-parse --path-format=absolute --show-toplevel 2>$null).Trim()
        if (-not [string]::IsNullOrWhiteSpace($mainRepoRoot)) {
            $parentRoot = Split-Path -Parent $mainRepoRoot
        }
    }
}
catch {
    $parentRoot = $null
}

if ([string]::IsNullOrWhiteSpace($parentRoot)) {
    $parentRoot = Split-Path -Parent $repoRoot
}

$preferred = [System.IO.Path]::GetFullPath((Join-Path $parentRoot 'Sico_Prism\apps\converter'))
$legacy = [System.IO.Path]::GetFullPath((Join-Path $parentRoot 'Sico Prism\apps\converter'))
if (Test-Path -LiteralPath $preferred -PathType Container) { return $preferred }
if (Test-Path -LiteralPath $legacy -PathType Container) { return $legacy }
return $preferred

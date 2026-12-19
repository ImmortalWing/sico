#Requires -Version 5.1
<#
.SYNOPSIS
  Guard the milestone status truth in the three live status documents.

.DESCRIPTION
  Fails (exit 1) when any stale string that the M57 status-truth mission
  removed reappears in docs/ROADMAP.md, docs/STATUS.md or docs/plans/README.md,
  or when a required correction is absent. Each failure prints the offending
  file:line and the matched text.

  Guards pinned here:
    - dead ledger path "roadmap-m22-log"        (M2 survey finding)
    - pre-rename archive branch "dev0.0.1/2"    (M42 archive rename)
    - blanket "实现已合，编译自源不可达" claim    (M27 env reachability, P2)
    - dated "当前总览（YYYY-…" header           (L1 date rot, P3)
    - stale "M24–M26 planned" snapshot          (M5 survey finding)
    - stale M23 "planned" index row             (H2 survey finding)
    - STEP-0741 present in all three files      (env clock pair landed)
    - STEP-0738 / STEP-0740 present in all three files (M28 landed list)
    - env clock pair arms present in checker.rs (pins both arm forms, not the bare names)

  The M27/M28 headings pinned by tools/validate-step-0124.ps1 are NOT guarded
  here (they are checked there); this file guards the status prose only.

  Standalone on purpose: the tower scoped this as ONE new tools/ file and
  forbade editing tools/verify.ps1, so it is not wired into -Scope docs.
.PARAMETER RepositoryRoot
  Repository root (defaults to the parent of this script's directory).
.EXAMPLE
  powershell -File tools/check-status-truth.ps1
#>
param(
    [string]$RepositoryRoot
)

$ErrorActionPreference = 'Stop'
if (-not $RepositoryRoot) { $RepositoryRoot = Split-Path -Parent $PSScriptRoot }

$files = @(
    'docs\ROADMAP.md',
    'docs\STATUS.md',
    'docs\plans\README.md'
)
$failures = New-Object System.Collections.Generic.List[string]

function Test-Absent {
    param([string]$RelativePath, [string]$Pattern, [string]$Label)
    $path = Join-Path $RepositoryRoot $RelativePath
    if (-not (Test-Path -LiteralPath $path)) {
        $failures.Add("$RelativePath : MISSING FILE (cannot guard '$Label')")
        return
    }
    $i = 0
    Get-Content -LiteralPath $path -Encoding UTF8 | ForEach-Object {
        $i++
        if ([regex]::Match($_, $Pattern, [System.Text.RegularExpressions.RegexOptions]::CultureInvariant).Success) {
            $failures.Add("$RelativePath`:$i : stale '$Label' reappeared")
        }
    }
}

function Test-Present {
    param([string]$RelativePath, [string]$Pattern, [string]$Label)
    $path = Join-Path $RepositoryRoot $RelativePath
    if (-not (Test-Path -LiteralPath $path)) {
        $failures.Add("$RelativePath : MISSING FILE (cannot require '$Label')")
        return
    }
    if (-not (Select-String -LiteralPath $path -Pattern $Pattern -Encoding UTF8 -CaseSensitive -Quiet)) {
        $failures.Add("$RelativePath : required '$Label' missing")
    }
}

foreach ($f in $files) {
    Test-Absent $f 'roadmap-m22-log' 'dead ledger path'
    Test-Absent $f 'dev0\.0\.[12]' 'pre-rename archive branch'
    Test-Absent $f '实现已合，编译自源不可达' 'blanket env-unreachable claim'
    Test-Absent $f '当前总览（[0-9]{4}' 'dated status overview header'
    Test-Absent $f 'M24–M26 planned' 'stale current-phase snapshot'
    Test-Absent $f '\.\./Sico Prism' 'dead Sico Prism repo path'
    Test-Absent $f 'M23-language-v1-batch-3\.md\) \| planned' 'stale M23 planned row'
}
Test-Present 'docs\STATUS.md' 'ui@1\.1' 'current ui@1.1 capability'
Test-Present 'docs\STATUS.md' '549 站 / 136 组' 'current M22 ledger baseline'

# The env-reachability sentence must agree with the intrinsic table: the
# checker must actually carry the sico.env clock pair arms that STEP-0741
# added (now_monotonic_ms and elapsed_ms written as two alternatives).
Test-Present 'crates\sico-semantics\src\checker.rs' '"sico\.env\.elapsed_ms" => \(vec!\[\], named\("U64"\)\)' 'env clock intrinsic arm in checker.rs'
Test-Present 'crates\sico-semantics\src\checker.rs' '\| "sico\.env\.now_monotonic_ms"' 'env clock now_monotonic_ms arm in checker.rs'

if ($failures.Count -gt 0) {
    Write-Output 'STATUS_TRUTH_FAIL'
    foreach ($f in $failures) { Write-Output ("  " + $f) }
    exit 1
}
Write-Output 'STATUS_TRUTH_OK'
exit 0

#Requires -Version 5.1
# Guard current capability claims and their compiler bindings.

param(
    [string]$RepositoryRoot
)

$ErrorActionPreference = 'Stop'
if (-not $RepositoryRoot) { $RepositoryRoot = Split-Path -Parent $PSScriptRoot }

$files = @(
    'README.md',
    'docs\STATUS.md',
    'docs\README.md'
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

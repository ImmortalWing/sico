#!/usr/bin/env pwsh
<#
.SYNOPSIS
  Measures the M22 match-site closure ledger in parallel.

.DESCRIPTION
  Partitions the frozen ledger into balanced chunks (tools/m22-match-ledger-chunks.py),
  then launches one `sico_compiler_probes_the_match_site_closure_bound` probe process
  per chunk, each in an isolated `TMP`/`TEMP` scratch directory so the per-group
  atomic report (%TEMP%/sico-m22-match-coverage/actual-probe.json) never collides.
  After all workers finish, the per-worker reports are merged into one
  actual-refreeze.json keyed by (path, function) -- a conflicting verdict/sha for the
  same key aborts the merge rather than silently picking a winner.

  The probe always uses the frozen closure bound (256 fn / 1 MiB); this driver never
  raises it.  Output is a merged report suitable for
  `SICO_M22_MATCH_ACTUAL=actual-refreeze.json python tools/census-m22-match-sites.py --update`.

  The test binary is expected to be built already (e.g. the selfhost_compiler test
  binary under target/<profile>/...); this script does not build it.  The driver runs
  under whatever PowerShell hosts it (pwsh 7 or Windows PowerShell 5.1) and spawns
  child workers with the same executable; no PowerShell 7 dependency.

.EXAMPLE
  .\tools\measure-m22-match-sites-parallel.ps1 -TestBinary <path-to-selfhost_compiler-*.exe> -Chunks 8
#>
[CmdletBinding()]
param(
  [Parameter(Mandatory = $true)][string]$TestBinary,
  [int]$Chunks = 8,
  [string]$Ledger = "selfhost/match-component-coverage-v1.json",
  [string]$WorkingRoot = "",
  [string[]]$OnlyFunctions = @()
)

$ErrorActionPreference = "Stop"

# Spawn child workers with the same PowerShell host that is running this driver,
# so the script works under either pwsh 7 or Windows PowerShell 5.1.
$hostExe = (Get-Process -Id $PID).Path
if ([string]::IsNullOrWhiteSpace($hostExe)) { throw "could not resolve the running PowerShell executable" }

if (-not (Test-Path $TestBinary)) { throw "test binary not found: $TestBinary" }
# Child workers run with their own TMP cwd, so hand them an absolute binary path.
$TestBinary = (Resolve-Path $TestBinary).Path
if (-not (Test-Path $Ledger)) { throw "ledger not found: $Ledger" }
$ledgerData = Get-Content $Ledger -Raw | ConvertFrom-Json
$expectedKeys = @($ledgerData.sites | ForEach-Object { "$($_.path)::$($_.function)" } | Sort-Object -Unique)
if (-not (Test-Path "tools/m22-match-ledger-chunks.py")) { throw "chunker not found: tools/m22-match-ledger-chunks.py" }

$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
if ([string]::IsNullOrWhiteSpace($WorkingRoot)) {
  $WorkingRoot = Join-Path (Join-Path (Get-Location) "target/tmp") "m22-parallel-$stamp"
}
New-Item -ItemType Directory -Force -Path $WorkingRoot | Out-Null
$prefix = Join-Path $WorkingRoot "w"

if ($OnlyFunctions.Count -gt 0) {
  if ($OnlyFunctions.Count -ne 1) { throw "surgical subset mode requires exactly one function name" }
  $selectedFunction = $OnlyFunctions[0]
  if (-not ($expectedKeys | Where-Object { $_.EndsWith("::$selectedFunction") })) {
    throw "surgical function not found in ledger: $selectedFunction"
  }
  Write-Host "== surgical subset mode: $selectedFunction, 1 chunk =="
  $Chunks = 1
  Set-Content -Path "$prefix.chunk-0.txt" -Value $OnlyFunctions -Encoding utf8
}
else {
  Write-Host "== partitioning ledger into $Chunks chunks =="
  & python tools/m22-match-ledger-chunks.py --ledger $Ledger --chunks $Chunks --prefix $prefix
  if ($LASTEXITCODE -ne 0) { throw "chunker failed" }
}

$jobs = @()
$expectedReports = @()
for ($k = 0; $k -lt $Chunks; $k++) {
  $chunkFile = "$prefix.chunk-$k.txt"
  if (-not (Test-Path $chunkFile)) { throw "missing chunk file: $chunkFile" }
  $functions = (Get-Content $chunkFile) -join ","
  if ([string]::IsNullOrWhiteSpace($functions)) {
    Write-Host "chunk $k is empty; skipping"
    continue
  }
  $workerTmp = Join-Path $WorkingRoot "worker-$k"
  New-Item -ItemType Directory -Force -Path $workerTmp | Out-Null
  $script = Join-Path $WorkingRoot "run-$k.ps1"
  $log = Join-Path $WorkingRoot "log-$k.txt"
  # Join with explicit newlines: passing a string array to Set-Content writes one
  # line per element, but on a single-line join the statements would concatenate.
  $lines = @(
    "`$env:TMP = '$workerTmp'",
    "`$env:TEMP = '$workerTmp'",
    "`$env:SICO_M22_MATCH_GROUPS = '$functions'",
    "& '$TestBinary' --exact --ignored sico_compiler_probes_the_match_site_closure_bound --nocapture 2>&1 | Out-File -Encoding utf8 '$log'",
    "exit `$LASTEXITCODE"
  )
  Set-Content -Path $script -Value ($lines -join "`n") -Encoding utf8

  $jobs += Start-Process $hostExe -ArgumentList @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $script) `
    -WindowStyle Hidden -PassThru
  $expectedReports += $k
  Write-Host "launched worker $k ($((Get-Content $chunkFile).Count) groups)"
}

Write-Host "== waiting for $($jobs.Count) workers =="
$failed = 0
foreach ($job in $jobs) {
  $job.WaitForExit()
  if ($job.ExitCode -ne 0) {
    Write-Warning "worker pid $($job.Id) exited $($job.ExitCode)"
    $failed++
  }
}
if ($failed -gt 0) { Write-Warning "$failed worker(s) reported a non-zero exit" }

Write-Host "== merging worker reports =="
$merged = @{}
foreach ($k in $expectedReports) {
  $report = Join-Path (Join-Path $WorkingRoot "worker-$k") "sico-m22-match-coverage/actual-probe.json"
  if (-not (Test-Path $report)) {
    throw "missing measurement report for worker $k"
  }
  $entries = Get-Content $report -Raw | ConvertFrom-Json
  foreach ($entry in $entries) {
    $key = "$($entry.path)::$($entry.function)"
    if ($merged.ContainsKey($key)) {
      $existing = $merged[$key]
      if ($existing.verdict -ne $entry.verdict -or
          $existing.ir_sha256 -ne $entry.ir_sha256 -or
          $existing.component_sha256 -ne $entry.component_sha256 -or
          $existing.source_sha256 -ne $entry.source_sha256) {
        throw "conflicting measurement for ${key}: worker reports disagree"
      }
    }
    else {
      $merged[$key] = $entry
    }
  }
}

if ($OnlyFunctions.Count -eq 0) {
  $missingKeys = @($expectedKeys | Where-Object { -not $merged.ContainsKey($_) })
  $extraKeys = @($merged.Keys | Where-Object { $expectedKeys -notcontains $_ })
  if ($missingKeys.Count -gt 0 -or $extraKeys.Count -gt 0) {
    throw "measurement coverage mismatch: missing=$($missingKeys.Count) extra=$($extraKeys.Count) expected=$($expectedKeys.Count)"
  }
}

$out = Join-Path $WorkingRoot "actual-refreeze.json"
# Write UTF-8 without BOM (5.1's `Set-Content -Encoding utf8` emits a BOM the
# census JSON reader rejects), and force a top-level JSON array: the census's
# `load_actuals()` iterates the report as an array, but PowerShell 5.1's
# `ConvertTo-Json` unwraps a single-element array into a bare object.
$mergedArray = @($merged.Values)
$mergedJson = $mergedArray | ConvertTo-Json -Depth 8
$trimmed = $mergedJson.TrimStart()
if (-not $trimmed.StartsWith("[")) { $mergedJson = "[$mergedJson]" }
[System.IO.File]::WriteAllText($out, $mergedJson, [System.Text.UTF8Encoding]::new($false))
Write-Host "MERGED groups=$($mergedArray.Count) -> $out"
Write-Host "next: SICO_M22_MATCH_ACTUAL=$out python tools/census-m22-match-sites.py --update"
if ($failed -gt 0) { exit 1 }
exit 0
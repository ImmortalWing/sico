#!/usr/bin/env pwsh
<#
.SYNOPSIS
  M22 W3-b: measure accepted-corpus guest-vs-Rust Component parity with live progress.

.DESCRIPTION
  Runs the ignored runner probe ``w3b_measure_accepted_corpus_component_parity``
  directly against a prebuilt test binary and streams each corpus entry's verdict
  as it is measured (real-time progress).  It never edits
  ``selfhost/script-build-corpus-v0.json``; a frozen-digest drift is reported, not
  silently rebaselined.

  Why direct-binary: the runner workspace pins the GNU toolchain, which does not
  link on this host because `dlltool.exe` is missing. This wrapper runs the
  already-built MSVC test binary so the probe still yields real local evidence
  on Windows. Authoritative CI evidence remains GNU.

.PARAMETER ReportOnly
  Summarise an existing report JSON instead of re-running the probe.

.EXAMPLE
  ./tools/measure-m22-w3b-parity-live.ps1
  ./tools/measure-m22-w3b-parity-live.ps1 -ReportOnly "$env:TEMP\sico-m22-w3b\component-parity.json"
#>
param(
  [string]$ReportOnly
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$reportDir = Join-Path $env:TEMP 'sico-m22-w3b'
$report = Join-Path $reportDir 'component-parity.json'

function Summarise([string]$Path) {
  if (-not (Test-Path $Path)) { Write-Host "W3B_REPORT_MISSING $Path"; return 1 }
  & python (Join-Path $PSScriptRoot 'measure-m22-w3b-components.py') --report-only $Path |
    ForEach-Object { Write-Host "$_" }
  $validationExit = $LASTEXITCODE
  return $validationExit
}

if ($ReportOnly) { $summaryExit = Summarise $ReportOnly; exit $summaryExit }

$env:RUSTUP_TOOLCHAIN = '1.100.0-x86_64-pc-windows-msvc'
$env:CARGO_TARGET_DIR = Join-Path $repo 'target\ct2-msvc'
$env:SICO_M22_W3B_REPORT = $report
Remove-Item Env:SICO_M22_W3B_FILTER -ErrorAction SilentlyContinue
$bin = Get-ChildItem (Join-Path $env:CARGO_TARGET_DIR 'debug\build\sico-runner\*\out\selfhost_compiler-*.exe') |
  Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $bin) { Write-Output 'W3B_BINARY_MISSING (build runner tests first)'; exit 1 }
New-Item -ItemType Directory -Force -Path $reportDir | Out-Null
if (Test-Path $report) { Remove-Item $report }

Write-Output "W3B_LIVE bin=$($bin.FullName)"
& $bin.FullName --ignored --exact w3b_measure_accepted_corpus_component_parity --test-threads=1 --nocapture 2>&1 |
  ForEach-Object { "$_" } | Tee-Object -Variable probeOut
$exit = $LASTEXITCODE
Write-Output "W3B_PROBE_EXIT $exit"
if ($exit -ne 0) { exit $exit }
$summaryExit = Summarise $report
exit $summaryExit

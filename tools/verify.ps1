<#
.SYNOPSIS
Unified, bounded-output verification entrypoint for the Sico repository.

.DESCRIPTION
Runs scoped verification suites with strict parameter validation. Full command
output is written to a log file under target/verify-logs/ so verbose build/test
logs do not flood agent context; only a concise summary (and failure tail) is
printed to stdout unless -VerboseOutput is set.

.PARAMETER Scope
Verification scope:
  - docs   : validate-step-0124.ps1 + git diff --check
  - match  : census-m22-match-sites.py --check (offline closure-digest freshness)
  - ui     : M24 runner UI e2e tests (ui_guest_visible, ui_frame_determinism,
             ui_click_routing, ui_authority, ui_source, g6_converter_pilot)
  - runner : full runner/sico-runner workspace tests
  - core   : root workspace fmt --check + clippy + test + module boundaries

.PARAMETER Filter
Optional cargo test filter string (applies to -Scope ui, runner, or core).

.PARAMETER LogDir
Directory for full verification logs. Defaults to <repo>/target/verify-logs.

.PARAMETER VerboseOutput
Stream raw command output directly to stdout in addition to the log file.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('docs', 'match', 'ui', 'runner', 'core')]
    [string]$Scope,

    [string]$Filter = '',

    [string]$LogDir = '',

    [switch]$VerboseOutput
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)

$repoRoot = (Resolve-Path (Split-Path -Parent $PSScriptRoot)).Path

# The converter reference app lives in the sibling Sico Prism project
# (STEP-0718). Resolve the MAIN checkout root, not this one: from a git
# worktree `$repoRoot` is the worktree root, so joining '../Sico Prism' to it
# would miss. --git-common-dir is the shared git dir, whose parent is the main
# checkout; git -C ... --show-toplevel then returns that checkout's root.
$prismAppDir = $null
try {
    $gitCommonDir = (git rev-parse --path-format=absolute --git-common-dir).Trim()
    $mainRepoRoot = (git -C (Split-Path -Parent $gitCommonDir) `
        rev-parse --path-format=absolute --show-toplevel).Trim()
    $prismAppDir = [System.IO.Path]::GetFullPath(
        (Join-Path $mainRepoRoot '..\Sico Prism\apps\converter'))
}
catch {
    # Not a git checkout: fall back to the sibling next to this checkout. The
    # pilot's own resolution panic stays the backstop for a missing directory.
    $prismAppDir = Join-Path (Split-Path -Parent $repoRoot) 'Sico Prism\apps\converter'
}
if ([string]::IsNullOrWhiteSpace($LogDir)) {
    $LogDir = Join-Path $repoRoot 'target\verify-logs'
}
New-Item -ItemType Directory -Force -Path $LogDir | Out-Null

$timestamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$logPath = Join-Path $LogDir ("verify-$Scope-$timestamp.log")

function Resolve-Cargo {
    $preferred = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
    if (Test-Path -LiteralPath $preferred) { return $preferred }
    $cmd = Get-Command cargo -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    throw "cargo executable not found at '$preferred' or in PATH."
}

function Invoke-LoggedStep {
    param(
        [Parameter(Mandatory = $true)][string]$Label,
        [Parameter(Mandatory = $true)][scriptblock]$Action
    )
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    Add-Content -LiteralPath $logPath -Value "=== STEP: $Label ===" -Encoding UTF8

    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $global:LASTEXITCODE = 0
    $threwError = $null
    try {
        $output = & $Action 2>&1
    }
    catch {
        $threwError = $_
        $output = @($_.ToString())
    }
    $exitCode = if ($null -ne $threwError) { 1 } else { [int]$global:LASTEXITCODE }
    $ErrorActionPreference = $prevEap
    $sw.Stop()

    $lines = @($output | ForEach-Object { $_.ToString() })
    if ($lines.Count -gt 0) {
        Add-Content -LiteralPath $logPath -Value $lines -Encoding UTF8
        if ($VerboseOutput) {
            $lines | ForEach-Object { Write-Output $_ }
        }
    }

    $elapsed = [Math]::Round($sw.Elapsed.TotalSeconds, 1)
    if ($exitCode -ne 0) {
        Write-Output ("[FAIL] $Label (exit=$exitCode, ${elapsed}s)")
        Write-Output ("  log: $logPath")
        $tail = @($lines | Select-Object -Last 30)
        if ($tail.Count -gt 0) {
            Write-Output '--- failure tail (last 30 lines) ---'
            $tail | ForEach-Object { Write-Output $_ }
        }
        exit $exitCode
    }

    $summaryLines = @($lines | Where-Object { $_ -match '^test result:|STEP_0124_OK|MODULE_BOUNDARIES|LEDGER_CURRENT|OK' })
    Write-Output ("[PASS] $Label (${elapsed}s)")
    if (-not $VerboseOutput -and $summaryLines.Count -gt 0) {
        $summaryLines | Select-Object -Last 10 | ForEach-Object { Write-Output ("  " + $_) }
    }
}

Push-Location $repoRoot
try {
    switch ($Scope) {
        'docs' {
            Invoke-LoggedStep -Label 'validate-step-0124' -Action {
                & (Join-Path $repoRoot 'tools\validate-step-0124.ps1')
            }
            Invoke-LoggedStep -Label 'git diff --check' -Action {
                & git diff --check
            }
        }
        'match' {
            Invoke-LoggedStep -Label 'match ledger freshness (offline)' -Action {
                & python (Join-Path $repoRoot 'tools\census-m22-match-sites.py') --check
            }
        }
        'ui' {
            $cargo = Resolve-Cargo
            $manifest = Join-Path $repoRoot 'runner\sico-runner\Cargo.toml'
            # The converter reference app lives in the sibling Sico Prism project
            # (STEP-0718); g6_converter_pilot resolves it through this variable
            # and fails loudly when the sibling checkout is missing.
            $env:SICO_PRISM_APP_DIR = $prismAppDir
            $targets = @(
                'ui_guest_visible',
                'ui_frame_determinism',
                'ui_click_routing',
                'ui_authority',
                'ui_source',
                'g6_converter_pilot'
            )
            Invoke-LoggedStep -Label 'runner UI e2e tests' -Action {
                $argsList = @('test', '--locked', '--offline', '--manifest-path', $manifest)
                foreach ($t in $targets) {
                    $argsList += @('--test', $t)
                }
                if (-not [string]::IsNullOrWhiteSpace($Filter)) {
                    $argsList += $Filter
                }
                & $cargo @argsList
            }
        }
        'runner' {
            $cargo = Resolve-Cargo
            $manifest = Join-Path $repoRoot 'runner\sico-runner\Cargo.toml'
            # The runner scope runs the whole workspace suite, which includes
            # g6_converter_pilot: same Sico Prism app resolution as the ui scope.
            $env:SICO_PRISM_APP_DIR = $prismAppDir
            Invoke-LoggedStep -Label 'runner workspace tests' -Action {
                $argsList = @('test', '--locked', '--offline', '--manifest-path', $manifest)
                if (-not [string]::IsNullOrWhiteSpace($Filter)) {
                    $argsList += $Filter
                }
                & $cargo @argsList
            }
        }
        'core' {
            $cargo = Resolve-Cargo
            $env:RUSTUP_TOOLCHAIN = '1.100.0-x86_64-pc-windows-gnu'
            $env:SICO_TEST_WASMTIME = & (Join-Path $repoRoot 'tools\ensure-wasmtime.ps1')

            Invoke-LoggedStep -Label 'cargo fmt --check' -Action {
                & $cargo fmt --all -- --check
            }
            Invoke-LoggedStep -Label 'cargo clippy' -Action {
                & $cargo clippy --locked --offline --workspace --all-targets --all-features -- -D warnings
            }
            Invoke-LoggedStep -Label 'cargo test (workspace)' -Action {
                $argsList = @('test', '--locked', '--offline', '--workspace', '--all-targets', '--all-features')
                if (-not [string]::IsNullOrWhiteSpace($Filter)) {
                    $argsList += $Filter
                }
                & $cargo @argsList
            }
            Invoke-LoggedStep -Label 'validate-module-boundaries' -Action {
                & (Join-Path $repoRoot 'tools\validate-module-boundaries.ps1')
            }
        }
    }

    Write-Output ("VERIFY_OK scope=$Scope log=$logPath")
}
finally {
    Pop-Location
}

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
  - docs   : validate-step-0124.ps1 + validate-v1-version-single-source.ps1 + user-guide switcher + status-truth guard + git diff --check
  - match  : census-m22-match-sites.py --check (offline closure-digest freshness)
  - ui     : M24 runner UI e2e tests (ui_guest_visible, ui_frame_determinism,
             ui_click_routing, ui_authority, ui_source)
  - runner : full runner/sico-runner workspace tests
  - core   : root workspace fmt --check + clippy + test + module boundaries

.PARAMETER Filter
Optional cargo test filter string (applies to -Scope ui, runner, or core).

.PARAMETER LogDir
Directory for full verification logs. Defaults to <repo>/target/verify-logs.

.PARAMETER Toolchain
Optional rustup toolchain name (e.g. 1.100.0-x86_64-pc-windows-msvc) to use for
the core scope. When omitted, the ambient toolchain declared by rust-toolchain.toml
is used. A named toolchain that rustup does not have installed fails with one typed
line naming it instead of a bare cargo exit code.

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

    [string]$Toolchain = '',

    [switch]$VerboseOutput
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)

$repoRoot = (Resolve-Path (Split-Path -Parent $PSScriptRoot)).Path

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

function Resolve-Rustup {
    $preferred = Join-Path $env:USERPROFILE '.cargo\bin\rustup.exe'
    if (Test-Path -LiteralPath $preferred) { return $preferred }
    $cmd = Get-Command rustup -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    throw "rustup executable not found at '$preferred' or in PATH."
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
            Invoke-LoggedStep -Label 'validate-v1-version-single-source' -Action {
                & (Join-Path $repoRoot 'tools\validate-v1-version-single-source.ps1')
            }
            Invoke-LoggedStep -Label 'user-guide switcher' -Action {
                & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repoRoot 'docs\user-guide\check-switcher.ps1')
            }
            Invoke-LoggedStep -Label 'status-truth guard' -Action {
                & (Join-Path $repoRoot 'tools\check-status-truth.ps1')
            }
            Invoke-LoggedStep -Label 'git diff --check' -Action {
                & git diff --check
            }
        }
        'match' {
            $python = & (Join-Path $repoRoot 'tools\ensure-python.ps1')
            Invoke-LoggedStep -Label 'match ledger freshness (offline)' -Action {
                & $python (Join-Path $repoRoot 'tools\census-m22-match-sites.py') --check
            }
        }
        'ui' {
            $cargo = Resolve-Cargo
            $manifest = Join-Path $repoRoot 'runner\sico-runner\Cargo.toml'
            $targets = @(
                'ui_guest_visible',
                'ui_frame_determinism',
                'ui_click_routing',
                'ui_authority',
                'ui_source'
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
            # The runner suite's process-* tests (process_corpus.rs,
            # process_abi_proof.rs and the `process_host` unit-test module)
            # require the sico-process-provider fixture bins (`argv_probe`,
            # `process_helper`) to already exist under the ROOT workspace's
            # target/debug: each one fails on its own named precondition ("run
            # `cargo build -p sico-process-provider --bins` first") instead of
            # building them. 14 tests cannot pass on a cold tree, so the bins
            # are built here first. They are a root-workspace product —
            # sico-process-provider is a member of the root workspace, not of
            # the runner workspace — so this step runs without `--manifest-path`.
            Invoke-LoggedStep -Label 'sico-process-provider fixture bins' -Action {
                & $cargo build --locked --offline -p sico-process-provider --bins
            }
            # The same serial/parallelism setting tools/run-ci.ps1 uses for this
            # suite, and for the same documented reasons: the RSS/handle budget
            # asserts measure the *process-wide* metrics of the test binary, so
            # under the default threaded harness sibling test allocations land
            # inside those measurements (deterministic 83 MB false growth on
            # this host); a test binary can also intermittently die at *process
            # teardown* with STATUS_ACCESS_VIOLATION after all of its
            # assertions passed, which `--no-fail-fast` keeps attempted and
            # reported. STEP-0536's timing-sensitive assert
            # (prepared_program_reruns_are_isolated_and_survive_a_trap) is
            # measured exactly once, in the first step below, on a machine that
            # is not still busy with the rest of the suite, and is skipped in
            # the second step — the ordering run-ci.ps1 uses for that assert.
            Invoke-LoggedStep -Label 'runner workspace tests (timing-sensitive, serial)' -Action {
                $argsList = @('test', '--locked', '--offline', '--no-fail-fast', '--manifest-path', $manifest, '--test', 'runner')
                if (-not [string]::IsNullOrWhiteSpace($Filter)) {
                    $argsList += $Filter
                }
                $argsList += @('--', '--test-threads=1')
                & $cargo @argsList
            }
            Invoke-LoggedStep -Label 'runner workspace tests (serial)' -Action {
                $argsList = @('test', '--locked', '--offline', '--no-fail-fast', '--manifest-path', $manifest)
                if (-not [string]::IsNullOrWhiteSpace($Filter)) {
                    $argsList += $Filter
                }
                $argsList += @('--', '--test-threads=1', '--skip', 'prepared_program_reruns_are_isolated_and_survive_a_trap')
                & $cargo @argsList
            }
        }
        'core' {
            $cargo = Resolve-Cargo
            if (-not [string]::IsNullOrWhiteSpace($Toolchain)) {
                $rustup = Resolve-Rustup
                # Resolve the name the way rustup itself does: partial channels
                # like "1.100.0" (the channel pinned in rust-toolchain.toml)
                # resolve to the installed <channel>-<host> toolchain. Accept
                # anything rustup resolves; refuse the rest with one typed line.
                # EAP is dropped to Continue for the probe because rustup's
                # stderr would otherwise throw a NativeCommandError.
                $prevEap = $ErrorActionPreference
                $ErrorActionPreference = 'Continue'
                & $rustup which --toolchain $Toolchain rustc 2>&1 | Out-Null
                $probeExit = $LASTEXITCODE
                $ErrorActionPreference = $prevEap
                if ($probeExit -ne 0) {
                    Write-Output "ERROR: toolchain '$Toolchain' is not installed by rustup; install it with 'rustup toolchain install $Toolchain' or pass an installed toolchain name."
                    exit 1
                }
                $env:RUSTUP_TOOLCHAIN = $Toolchain
            }
            elseif (Test-Path -LiteralPath Env:RUSTUP_TOOLCHAIN) {
                Remove-Item -LiteralPath Env:RUSTUP_TOOLCHAIN
            }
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

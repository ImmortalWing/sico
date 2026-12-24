<#
.SYNOPSIS
Unified, bounded-output verification entrypoint for the Sico repository.

.DESCRIPTION
Runs scoped verification suites with strict parameter validation. Full command
output is written to a log file under target/verify-logs/ so verbose build/test
logs do not flood agent context; only a concise summary (and failure tail) is
printed to stdout unless -VerboseOutput is set.

The core and runner scopes' test phases are bounded and honest: the test
targets are built once (`cargo test --no-run`), every test binary is then
executed serially under a per-binary wall clock, and a binary that does not
return by its bound is killed (process tree) and reported as a typed
TEST_TIMEOUT naming that binary. The phase continues past failures, so one bad
binary cannot hide the rest. -Scope runner needs the same bound as -Scope
core: it is a separate Cargo workspace that the core sweep cannot reach, and on
dev its `selfhost_compiler` binary was still running with 3000+ s CPU an hour
into the serial step (the scope was killed at 7200 s with no typed output).

The core scope also builds the sico-runner debug binary before its test phase.
runner/sico-runner is a separate Cargo workspace that the root
`cargo test --workspace` never builds, but the MCP harness_run integration test
(gate 4c, M97) hard-requires `runner/sico-runner/target/debug/sico-runner.exe`
and fails loudly when it is absent; on a clean tree -Scope core would otherwise
go red for a reason unrelated to the code under test. -Scope core builds the
runner under the MSVC toolchain (ring, pulled in by sico-http-provider and
wasmtime, needs cl.exe; it cannot build under GNU, which needs gcc.exe) and
exports SICO_RUNNER to the test environment, so the scope stays hermetic and the
gate-4c test really executes. A runner binary already present is reused, not
rebuilt.

.PARAMETER Scope
Verification scope:
  - docs   : validate-product-docs.ps1 + validate-v1-version-single-source.ps1 + user-guide switcher + status-truth guard + git diff --check + validate-release-gate-contract.ps1
  - match  : census-m22-match-sites.py --check (offline closure-digest freshness)
  - ui     : M24 runner UI e2e tests (ui_guest_visible, ui_frame_determinism,
             ui_click_routing, ui_authority, ui_source)
  - runner : full runner/sico-runner workspace tests
  - core   : root workspace fmt --check + clippy + test + module boundaries; runner prerequisite builds the runner/sico-runner debug binary under MSVC and exports SICO_RUNNER

.PARAMETER Filter
Optional cargo test filter string (applies to -Scope ui, runner, or core).

.PARAMETER LogDir
Directory for full verification logs. Defaults to <repo>/target/verify-logs.

.PARAMETER Toolchain
Optional rustup toolchain name (e.g. 1.100.0-x86_64-pc-windows-msvc) to use for
the core scope. When omitted, the ambient toolchain declared by rust-toolchain.toml
is used. For the core scope's runner prerequisite a named toolchain is resolved to
its real host with `rustup which --toolchain <name> rustc`, so a partial channel
such as 1.100.0 resolves to the installed MSVC triple and is accepted; only a GNU
host is refused (ring needs MSVC cl.exe, not GNU gcc.exe). A name rustup cannot
resolve fails with one typed line naming it instead of a bare cargo exit code.

.PARAMETER VerboseOutput
Stream raw command output directly to stdout in addition to the log file.

.PARAMETER CoreTestTimeoutSec
Wall clock, in seconds, for each workspace test binary in the core scope's test
run. A binary still running when its bound expires is killed (its whole process
tree) and reported as a typed `TEST_TIMEOUT` naming the binary and its log,
instead of hanging the scope. Defaults to 300; the slowest healthy binary
observed in this workspace is `sico_http_provider` at ~30 s (49 tests), so the
default leaves roughly 10x margin over the observed maximum.

.PARAMETER CoreTestBuildTimeoutSec
Wall clock, in seconds, for the core scope's test-target build
(`cargo test --no-run`). Exceeding it is reported as a typed
`TEST_BUILD_TIMEOUT` instead of hanging the scope. Defaults to 1800.

.PARAMETER RunnerTestTimeoutSec
Wall clock, in seconds, for each workspace test binary in the runner scope's
test run. A binary still running when its bound expires is killed (its whole
process tree) and reported as a typed `TEST_TIMEOUT` naming the binary and its
log, instead of hanging the scope. Defaults to 10800; the runner suite is the
M22 differential corpus and its slowest binary (`selfhost_compiler`, 335 tests)
is the long pole — on dev b283300 it was still running at 6120 s wall (3000+ s
CPU) and the full `-Scope runner` had not finished when killed at 7200 s, so
the default is a generous guardrail that turns a true hang into a typed error
rather than a tight bound. The exact slowest-binary wall time is a documented
gap: the full suite is not run as part of the bounded proof (see the M80
evidence note).

.PARAMETER RunnerTestBuildTimeoutSec
Wall clock, in seconds, for the runner scope's test-target build
(`cargo test --no-run`). Exceeding it is reported as a typed
`TEST_BUILD_TIMEOUT` instead of hanging the scope. Defaults to 1800.

.PARAMETER RunnerBuildTimeoutSec
Wall clock, in seconds, for the core scope's sico-runner prerequisite build
(`cargo build --manifest-path runner/sico-runner/Cargo.toml`). Exceeding it is
reported as a typed `RUNNER_BUILD_TIMEOUT` instead of hanging the scope.
Defaults to 1800; the runner workspace build was measured at ~3 minutes on a
cold tree (M76 evidence), so this is a generous guardrail.

.PARAMETER RunnerPartition
Optional split for `-Scope runner` so the ~75-minute M22 `selfhost_compiler`
differential binary does not block feedback on the rest of the runner suite:
  - all      : (default) timing-sensitive + every runner binary including selfhost_compiler
  - fast     : timing-sensitive + every runner binary EXCEPT selfhost_compiler
  - selfhost : only the selfhost_compiler binary
Partial partitions print `VERIFY_OK scope=runner partition=<name>` and never
claim full `VERIFY_OK scope=runner`.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('docs', 'match', 'ui', 'runner', 'core')]
    [string]$Scope,

    [string]$Filter = '',

    [ValidateSet('all', 'fast', 'selfhost')]
    [string]$RunnerPartition = 'all',

    [string]$LogDir = '',

    [string]$Toolchain = '',

    [ValidateRange(1, 86400)]
    [int]$CoreTestTimeoutSec = 300,

    [ValidateRange(1, 86400)]
    [int]$CoreTestBuildTimeoutSec = 1800,

    [ValidateRange(1, 86400)]
    [int]$RunnerTestTimeoutSec = 10800,

    [ValidateRange(1, 86400)]
    [int]$RunnerTestBuildTimeoutSec = 1800,

    [ValidateRange(1, 86400)]
    [int]$RunnerBuildTimeoutSec = 1800,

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

function Resolve-RunnerToolchainHost {
    <#
    Returns @{ Host = msvc|gnu|unknown|unresolvable; Name = <toolchain name> } for a
    named rustup toolchain. The host is read off the rustc path returned by
    `rustup which --toolchain <name> rustc`, which also resolves partial channels
    (e.g. 1.100.0 -> 1.100.0-x86_64-pc-windows-msvc on this host) to the installed
    full triple, so a valid MSVC alias is never misread as GNU. When rustup cannot
    resolve the name (not installed), Host is 'unresolvable'.
    #>
    param([Parameter(Mandatory = $true)][string]$Toolchain)
    $rustup = Resolve-Rustup
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $rustcPath = (& $rustup which --toolchain $Toolchain rustc 2>&1 | Out-String).Trim()
    $exit = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    if ($exit -eq 0 -and -not [string]::IsNullOrWhiteSpace($rustcPath) -and
            $rustcPath -match 'toolchains\\([^\\]+)\\bin\\rustc\.exe') {
        $name = $Matches[1]
        if ($name -match '-pc-windows-gnu') { return @{ Host = 'gnu'; Name = $name } }
        if ($name -match '-pc-windows-msvc') { return @{ Host = 'msvc'; Name = $name } }
        return @{ Host = 'unknown'; Name = $name }
    }
    return @{ Host = 'unresolvable'; Name = $Toolchain }
}

function Resolve-RunnerToolchain {
    <#
    Returns the MSVC toolchain name the sico-runner prerequisite build must use.
    The runner pulls in ring (via sico-http-provider and wasmtime), whose cc-rs
    build needs a real C toolchain: under the GNU target that is gcc.exe, under
    MSVC it is cl.exe. The pinned M99 design builds the runner under MSVC
    because on this host it cannot build under GNU, so -Scope core must never
    hand the runner build to a GNU toolchain even when -Toolchain names one.
    Resolution: an explicit -Toolchain is resolved to its real host by rustup and
    only a GNU host is refused (with a message naming the resolved toolchain and
    the reason); an unresolvable name is refused as such. Otherwise the installed
    MSVC toolchain matching the root rust-toolchain.toml channel; otherwise the
    first installed MSVC toolchain; otherwise an actionable refusal naming the
    exact fix.
    #>
    if (-not [string]::IsNullOrWhiteSpace($Toolchain)) {
        $resolved = Resolve-RunnerToolchainHost -Toolchain $Toolchain
        if ($resolved.Host -eq 'gnu') {
            throw ("ERROR: the runner prerequisite cannot build under toolchain '{0}': rustup resolves it to the GNU host, but ring (pulled in by sico-http-provider and wasmtime) needs MSVC cl.exe, not GNU gcc.exe; " +
                "pass an MSVC toolchain via -Toolchain, e.g. -Toolchain 1.100.0-x86_64-pc-windows-msvc") -f $resolved.Name
        }
        if ($resolved.Host -eq 'unresolvable' -or $resolved.Host -eq 'unknown') {
            throw ("ERROR: toolchain '{0}' could not be resolved to an MSVC host by rustup ('rustup which --toolchain {1} rustc' found no installed toolchain); " +
                "install it with 'rustup toolchain install {0}' or pass an installed MSVC toolchain, e.g. -Toolchain 1.100.0-x86_64-pc-windows-msvc") -f $resolved.Name, $Toolchain
        }
        return $resolved.Name
    }
    $rustup = Resolve-Rustup
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $list = & $rustup toolchain list 2>&1
    $ErrorActionPreference = $prevEap
    $installed = @($list | ForEach-Object { ($_ -split '\s+')[0] } |
        Where-Object { $_ -match '-pc-windows-msvc$' })
    if ($installed.Count -eq 0) {
        throw "ERROR: no MSVC toolchain is installed (the runner cannot build under GNU: ring needs cl.exe); install one with 'rustup toolchain install 1.100.0-x86_64-pc-windows-msvc'."
    }
    $channel = $null
    $toolchainToml = Join-Path $repoRoot 'rust-toolchain.toml'
    if (Test-Path -LiteralPath $toolchainToml) {
        $channelLine = Select-String -LiteralPath $toolchainToml -Pattern 'channel\s*=\s*"([^"]+)"' | Select-Object -First 1
        if ($channelLine) { $channel = $channelLine.Matches[0].Groups[1].Value }
    }
    if (-not [string]::IsNullOrWhiteSpace($channel)) {
        $match = $installed | Where-Object { $_ -match [regex]::Escape($channel) }
        if ($match) { return $match | Select-Object -First 1 }
    }
    return $installed | Select-Object -First 1
}

function Invoke-BoundedProcess {
    <#
    Runs a process to completion under a wall clock, buffering its stdout and
    stderr (ReadToEndAsync) and writing both to files after the process exits
    or is killed, so the last line a hung process printed survives a kill.
    Returns a summary object with TimedOut, ExitCode and Elapsed.

    Windows PowerShell 5.1 runs .NET Framework, so Start-Process with
    -RedirectStandardOutput leaves ExitCode unpopulated; this drives
    System.Diagnostics.Process directly (UseShellExecute=false, piped streams
    drained by ReadToEndAsync) and reads ExitCode after WaitForExit. On timeout
    the whole process tree is killed and ExitCode is reported as -1.
    #>
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [string[]]$ArgumentList = @(),
        [Parameter(Mandatory = $true)][string]$WorkingDirectory,
        [Parameter(Mandatory = $true)][string]$StdoutFile,
        [Parameter(Mandatory = $true)][string]$StderrFile,
        [Parameter(Mandatory = $true)][int]$TimeoutSec
    )
    $info = [System.Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $FilePath
    $info.Arguments = (@($ArgumentList | ForEach-Object { '"' + ($_ -replace '"', '\"') + '"' })) -join ' '
    $info.WorkingDirectory = $WorkingDirectory
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.CreateNoWindow = $true
    $proc = [System.Diagnostics.Process]::new()
    $proc.StartInfo = $info
    if (-not $proc.Start()) { throw "could not start '$FilePath'" }
    $outTask = $proc.StandardOutput.ReadToEndAsync()
    $errTask = $proc.StandardError.ReadToEndAsync()
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $timedOut = $false
    while ($true) {
        if ($sw.Elapsed.TotalSeconds -ge $TimeoutSec) {
            $timedOut = $true
            & taskkill /T /F /PID $proc.Id 2>&1 | Out-Null
            if (-not $proc.WaitForExit(5000)) { try { $proc.Kill() } catch { } }
            break
        }
        $proc.Refresh()
        if ($proc.HasExited) { break }
        Start-Sleep -Milliseconds 250
    }
    if (-not $timedOut) { $proc.WaitForExit() }
    $sw.Stop()
    $stdout = ''
    $stderr = ''
    try { $stdout = $outTask.GetAwaiter().GetResult() } catch { }
    try { $stderr = $errTask.GetAwaiter().GetResult() } catch { }
    if (-not [string]::IsNullOrEmpty($stdout)) {
        [System.IO.File]::WriteAllText($StdoutFile, $stdout, [System.Text.Encoding]::UTF8)
    }
    if (-not [string]::IsNullOrEmpty($stderr)) {
        [System.IO.File]::WriteAllText($StderrFile, $stderr, [System.Text.Encoding]::UTF8)
    }
    return [pscustomobject]@{
        TimedOut = $timedOut
        ExitCode = if ($timedOut) { -1 } else { [int]$proc.ExitCode }
        Elapsed  = [Math]::Round($sw.Elapsed.TotalSeconds, 1)
    }
}

function Invoke-BoundedTestPhase {
    <#
    Builds a scope's test targets once (Phase 1) and runs every enumerated
    test binary serially under its own wall clock (Phase 2), both via
    Invoke-BoundedProcess. Shared by -Scope core and -Scope runner so the
    runner workspace gets the same per-binary bound the core scope got in M76
    instead of an unbounded `cargo test`. A binary that does not return by its
    bound is killed (whole process tree) and reported as a typed
    `ERROR: TEST_TIMEOUT scope=<scope>` naming the binary, its wall time, the
    limit and its log; the build is bounded by BuildTimeoutSec and reported as
    `TEST_BUILD_TIMEOUT`. Phase 2 keeps going after a failure or a timeout, so
    one bad binary cannot hide the rest (cargo --no-fail-fast semantics; the
    harness itself rejects --no-fail-fast, so the bound lives here, not in the
    harness arguments). Each binary gets its own log under $BinLogDir so the
    last test it printed survives a stall instead of being buffered away.
    Sets $global:LASTEXITCODE to the phase exit code (0 on clean, non-zero on
    any timeout/failure) and returns nothing but the diagnostic strings, so a
    caller must read $global:LASTEXITCODE rather than capture the output.
    #>
    param(
        [Parameter(Mandatory = $true)][string]$Scope,
        [Parameter(Mandatory = $true)][string]$Cargo,
        [Parameter(Mandatory = $true)][string]$WorkingDir,
        [Parameter(Mandatory = $true)][string]$PhaseLog,
        [Parameter(Mandatory = $true)][string]$BuildStderr,
        [Parameter(Mandatory = $true)][string]$BinLogDir,
        [Parameter(Mandatory = $true)][string[]]$BuildArgs,
        [string[]]$HarnessArgs = @(),
        [Parameter(Mandatory = $true)][int]$BuildTimeoutSec,
        [Parameter(Mandatory = $true)][int]$RunTimeoutSec,
        [string]$Filter = '',
        [string[]]$ExcludeTargets = @()
    )
    $phaseExit = 0
    New-Item -ItemType Directory -Force -Path $BinLogDir | Out-Null

    # Phase 1: build every test target once, in JSON so the run phase can
    # enumerate exactly the binaries cargo would execute.
    $buildResult = Invoke-BoundedProcess -FilePath $Cargo -ArgumentList $BuildArgs `
        -WorkingDirectory $WorkingDir `
        -StdoutFile $PhaseLog `
        -StderrFile $BuildStderr `
        -TimeoutSec $BuildTimeoutSec
    if ($buildResult.TimedOut) {
        Write-Output ("ERROR: TEST_BUILD_TIMEOUT scope={0} limit={1}s" -f $Scope, $BuildTimeoutSec)
        $phaseExit = 1
    }
    elseif ($buildResult.ExitCode -ne 0) {
        Write-Output ("ERROR: TEST_BUILD_FAILED scope={0} exit={1}" -f $Scope, $buildResult.ExitCode)
        Get-Content -LiteralPath $BuildStderr -ErrorAction SilentlyContinue |
            Select-Object -Last 30 | ForEach-Object { Write-Output $_ }
        $phaseExit = $buildResult.ExitCode
    }

    $binaries = @()
    if ($phaseExit -eq 0) {
        foreach ($line in (Get-Content -LiteralPath $PhaseLog -Encoding UTF8)) {
            if ([string]::IsNullOrWhiteSpace($line)) { continue }
            try { $artifact = $line | ConvertFrom-Json -ErrorAction Stop } catch { continue }
            if ($artifact.reason -ne 'compiler-artifact') { continue }
            if (-not $artifact.executable) { continue }
            if (-not $artifact.profile.test) { continue }
            if ($ExcludeTargets -contains [string]$artifact.target.name) { continue }
            $binaries += [pscustomobject]@{
                Exe      = [string]$artifact.executable
                Target   = [string]$artifact.target.name
                Manifest = [string]$artifact.manifest_path
            }
        }
        if ($binaries.Count -eq 0) {
            Write-Output ("ERROR: TEST_ENUM_FAILED scope={0}: no test binary enumerated" -f $Scope)
            $phaseExit = 1
        }
        else {
            Write-Output ("test binaries: {0}" -f $binaries.Count)
        }
    }

    # The log name must carry BOTH the package and the target: two crates can
    # ship a test target with the same name (sico-app-cli and sico-cli both
    # have one named `cli`), and naming a log from the target alone would have
    # the second binary overwrite the first's output. Drop stale logs for
    # targets that no longer exist so a later report never cites a previous
    # run's file. The sweep only runs when binaries were actually enumerated:
    # a build failure (empty $binaries) must leave the previous run's evidence
    # intact.
    $expectedLogs = @{}
    foreach ($binary in $binaries) {
        $safePkg = (Split-Path -Leaf (Split-Path -Parent $binary.Manifest)) -replace '[^A-Za-z0-9._-]', '_'
        $safeTarget = ($binary.Target -replace '[^A-Za-z0-9._-]', '_')
        $expectedLogs[$safePkg + '-' + $safeTarget + '.log'] = $true
    }
    if ($binaries.Count -gt 0) {
        Get-ChildItem -LiteralPath $BinLogDir -Filter '*.log' -ErrorAction SilentlyContinue | ForEach-Object {
            if (-not $expectedLogs.ContainsKey($_.Name)) {
                $staleErr = $_.FullName + '.err'
                Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue
                if (Test-Path -LiteralPath $staleErr) { Remove-Item -LiteralPath $staleErr -Force -ErrorAction SilentlyContinue }
            }
        }
    }

    $passed = 0
    $failed = @()
    $timedOut = @()
    foreach ($binary in $binaries) {
        $safePkg = (Split-Path -Leaf (Split-Path -Parent $binary.Manifest)) -replace '[^A-Za-z0-9._-]', '_'
        $safeName = ($binary.Target -replace '[^A-Za-z0-9._-]', '_')
        $binaryLog = Join-Path $BinLogDir ($safePkg + '-' + $safeName + '.log')
        # Distinct name from the $HarnessArgs parameter: PowerShell variable
        # names are case-insensitive, so a loop-local $harnessArgs would be the
        # same variable as [string[]]$HarnessArgs — it would be overwritten with
        # @() above and then added to itself, dropping every harness flag
        # (--test-threads=1, --skip ...) before it reaches the binary.
        $runArgs = @()
        if (-not [string]::IsNullOrWhiteSpace($Filter)) { $runArgs += @($Filter) }
        $runArgs += $HarnessArgs
        # Diagnostics: with SICO_VERIFY_ECHO_ARGV set, print the exact argv this
        # binary is launched with, so a run can prove the harness flags reach the
        # binary instead of being read off the source. Silent by default.
        if ($env:SICO_VERIFY_ECHO_ARGV) {
            Write-Output ("  argv scope={0} target={1} args=[{2}]" -f $Scope, $binary.Target, ($runArgs -join ' '))
        }
        try {
            $result = Invoke-BoundedProcess -FilePath $binary.Exe `
                -ArgumentList $runArgs `
                -WorkingDirectory (Split-Path -Parent $binary.Manifest) `
                -StdoutFile $binaryLog `
                -StderrFile ($binaryLog + '.err') `
                -TimeoutSec $RunTimeoutSec
        }
        catch {
            $failed += [pscustomobject]@{ Target = $binary.Target; Exe = $binary.Exe; Exit = -1; Secs = 0; Log = $binaryLog }
            Write-Output ("  FAIL {0} (could not launch: {1})" -f $binary.Target, $_.Exception.Message)
            continue
        }
        if ($result.TimedOut) {
            $timedOut += [pscustomobject]@{ Target = $binary.Target; Exe = $binary.Exe; Secs = $result.Elapsed; Log = $binaryLog }
            Write-Output ("  TIMEOUT {0} ({1}s, limit {2}s)" -f $binary.Target, $result.Elapsed, $RunTimeoutSec)
        }
        elseif ($result.ExitCode -ne 0) {
            $failed += [pscustomobject]@{ Target = $binary.Target; Exe = $binary.Exe; Exit = $result.ExitCode; Secs = $result.Elapsed; Log = $binaryLog }
            Write-Output ("  FAIL {0} (exit {1}, {2}s)" -f $binary.Target, $result.ExitCode, $result.Elapsed)
        }
        else { $passed++ }
    }

    if ($binaries.Count -gt 0) {
        Write-Output ("test result: {0} passed; {1} failed; {2} timed out; of {3} binaries" -f $passed, $failed.Count, $timedOut.Count, $binaries.Count)
    }
    if ($timedOut.Count -gt 0) {
        Write-Output ("ERROR: TEST_TIMEOUT scope={0} binaries={1}" -f $Scope, $timedOut.Count)
        foreach ($timed in $timedOut) {
            Write-Output ("  TIMEOUT target={0} binary={1} wall={2}s limit={3}s log={4}" -f $timed.Target, $timed.Exe, $timed.Secs, $RunTimeoutSec, $timed.Log)
        }
    }
    if ($failed.Count -gt 0) {
        foreach ($bad in $failed) {
            Write-Output ("  FAIL target={0} binary={1} exit={2} wall={3}s log={4}" -f $bad.Target, $bad.Exe, $bad.Exit, $bad.Secs, $bad.Log)
        }
    }
    if ($timedOut.Count -gt 0 -or $failed.Count -gt 0) { $phaseExit = 1 }
    # Invoke-LoggedStep reads $global:LASTEXITCODE after the action to decide
    # PASS/FAIL; the diagnostic lines above travel on the output stream, so the
    # exit code must not ride the same stream (a `return` here would be
    # concatenated with the Write-Output lines into an array and the caller's
    # `[int]` cast would fail). Set the global instead.
    $global:LASTEXITCODE = $phaseExit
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

    $summaryLines = @($lines | Where-Object { $_ -match '^test result:|PRODUCT_DOCS_OK|MODULE_BOUNDARIES|LEDGER_CURRENT|VALIDATE_RELEASE_GATE_CONTRACT_OK|OK' })
    Write-Output ("[PASS] $Label (${elapsed}s)")
    if (-not $VerboseOutput -and $summaryLines.Count -gt 0) {
        $summaryLines | Select-Object -Last 10 | ForEach-Object { Write-Output ("  " + $_) }
    }
}

Push-Location $repoRoot
try {
    switch ($Scope) {
        'docs' {
            Invoke-LoggedStep -Label 'validate-product-docs' -Action {
                & (Join-Path $repoRoot 'tools\validate-product-docs.ps1')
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
            # The v1.0 release-gate contract (release-gate-contract-v1.json) and
            # the current-decision register (docs/ledger/decision-register-v1.json)
            # are machine-checked here so a contract that silently rots cannot stay
            # green just because nothing else reads it. It runs as its own
            # powershell process (the same idiom the user-guide switcher step
            # uses) rather than with the call operator: this script's
            # Set-StrictMode -Version Latest is inherited by called scripts and
            # would turn the validator's `$r.source_clause` access on requirements
            # without that field into a hard error. In a child process the
            # validator resolves both files against its own repoRoot, so it checks
            # the tree verify.ps1 ran from (this worktree), not the invoking one.
            # A child that exits 0 without printing its summary line is also a
            # failure: an empty stub could otherwise pass silently, so the step
            # asserts the summary token is present before reporting green.
            Invoke-LoggedStep -Label 'validate-release-gate-contract' -Action {
                $validatorOut = & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repoRoot 'tools\validate-release-gate-contract.ps1') 2>&1
                if ($LASTEXITCODE -eq 0 -and -not ($validatorOut -match 'VALIDATE_RELEASE_GATE_CONTRACT_OK')) {
                    $validatorOut += 'VALIDATE_RELEASE_GATE_CONTRACT_OK_MISSING: validator exited 0 without its summary line'
                    $global:LASTEXITCODE = 1
                }
                $validatorOut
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
            if ($RunnerPartition -ne 'selfhost') {
                Invoke-LoggedStep -Label 'runner workspace tests (timing-sensitive, serial)' -Action {
                    Invoke-BoundedTestPhase `
                        -Scope 'runner' `
                        -Cargo $cargo `
                        -WorkingDir $repoRoot `
                        -PhaseLog (Join-Path $LogDir 'runner-test-timing-targets.json') `
                        -BuildStderr (Join-Path $LogDir 'runner-test-timing-build.stderr') `
                        -BinLogDir (Join-Path $LogDir 'runner-test-binaries-timing') `
                        -BuildArgs @('test', '--locked', '--offline', '--no-fail-fast',
                            '--manifest-path', $manifest, '--test', 'runner',
                            '--no-run', '--message-format=json') `
                        -HarnessArgs @('--test-threads=1') `
                        -BuildTimeoutSec $RunnerTestBuildTimeoutSec `
                        -RunTimeoutSec $RunnerTestTimeoutSec `
                        -Filter $Filter
                }
            }
            if ($RunnerPartition -eq 'selfhost') {
                Invoke-LoggedStep -Label 'runner workspace tests (selfhost_compiler, serial)' -Action {
                    Invoke-BoundedTestPhase `
                        -Scope 'runner' `
                        -Cargo $cargo `
                        -WorkingDir $repoRoot `
                        -PhaseLog (Join-Path $LogDir 'runner-test-selfhost-targets.json') `
                        -BuildStderr (Join-Path $LogDir 'runner-test-selfhost-build.stderr') `
                        -BinLogDir (Join-Path $LogDir 'runner-test-binaries-selfhost') `
                        -BuildArgs @('test', '--locked', '--offline', '--no-fail-fast',
                            '--manifest-path', $manifest, '--test', 'selfhost_compiler',
                            '--no-run', '--message-format=json') `
                        -HarnessArgs @('--test-threads=1') `
                        -BuildTimeoutSec $RunnerTestBuildTimeoutSec `
                        -RunTimeoutSec $RunnerTestTimeoutSec `
                        -Filter $Filter
                }
            }
            else {
                $exclude = if ($RunnerPartition -eq 'fast') { @('selfhost_compiler') } else { @() }
                $label = if ($RunnerPartition -eq 'fast') {
                    'runner workspace tests (fast, excluding selfhost_compiler, serial)'
                }
                else {
                    'runner workspace tests (serial)'
                }
                Invoke-LoggedStep -Label $label -Action {
                    Invoke-BoundedTestPhase `
                        -Scope 'runner' `
                        -Cargo $cargo `
                        -WorkingDir $repoRoot `
                        -PhaseLog (Join-Path $LogDir 'runner-test-targets.json') `
                        -BuildStderr (Join-Path $LogDir 'runner-test-build.stderr') `
                        -BinLogDir (Join-Path $LogDir 'runner-test-binaries') `
                        -BuildArgs @('test', '--locked', '--offline', '--no-fail-fast',
                            '--manifest-path', $manifest,
                            '--no-run', '--message-format=json') `
                        -HarnessArgs @('--test-threads=1', '--skip', 'prepared_program_reruns_are_isolated_and_survive_a_trap') `
                        -BuildTimeoutSec $RunnerTestBuildTimeoutSec `
                        -RunTimeoutSec $RunnerTestTimeoutSec `
                        -Filter $Filter `
                        -ExcludeTargets $exclude
                }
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

            # Gate 4c prerequisite (M97): the harness_run integration test in
            # crates/sico-mcp-server/tests/harness_mcp.rs hard-requires the
            # sico-runner debug binary and fails loudly when it is absent.
            # runner/sico-runner is a SEPARATE cargo workspace, so the root
            # `cargo test --workspace` below never builds it; on a clean tree
            # this scope would go red for a reason unrelated to the code under
            # test. Build it here under the MSVC toolchain (ring, pulled in by
            # sico-http-provider/wasmtime, needs cl.exe and cannot build under
            # GNU, which needs gcc.exe) and export SICO_RUNNER so the scope is
            # hermetic and the gate-4c test really executes. A runner already
            # present at the canonical path is reused (the release gate
            # pre-builds it), never rebuilt. When CARGO_TARGET_DIR redirects
            # the build off the repo drive, the ~26 MB exe is copied back to
            # the canonical path the test asserts (the pinned design has the
            # test resolve SICO_RUNNER first; that test-side change is a
            # follow-up, so -Scope core populates both until it lands).
            Invoke-LoggedStep -Label 'runner prerequisite (sico-runner debug binary)' -Action {
                $runnerManifest = Join-Path $repoRoot 'runner\sico-runner\Cargo.toml'
                $canonicalExe = Join-Path $repoRoot 'runner\sico-runner\target\debug\sico-runner.exe'
                if (Test-Path -LiteralPath $canonicalExe -PathType Leaf) {
                    Write-Output ("runner already present: {0}" -f $canonicalExe)
                }
                else {
                    $builtExe = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
                        Join-Path $env:CARGO_TARGET_DIR 'debug\sico-runner.exe'
                    }
                    else {
                        $canonicalExe
                    }
                    $runnerToolchain = Resolve-RunnerToolchain
                    Write-Output ("building runner workspace (toolchain {0}) ..." -f $runnerToolchain)
                    $hadToolchain = Test-Path -LiteralPath Env:RUSTUP_TOOLCHAIN
                    $savedToolchain = if ($hadToolchain) { $env:RUSTUP_TOOLCHAIN } else { $null }
                    $buildResult = $null
                    $launchFailed = $false
                    try {
                        $env:RUSTUP_TOOLCHAIN = $runnerToolchain
                        $buildResult = Invoke-BoundedProcess -FilePath $cargo `
                            -ArgumentList @('build', '--locked', '--offline', '--manifest-path', $runnerManifest) `
                            -WorkingDirectory $repoRoot `
                            -StdoutFile (Join-Path $LogDir 'runner-prereq-build.log') `
                            -StderrFile (Join-Path $LogDir 'runner-prereq-build.stderr') `
                            -TimeoutSec $RunnerBuildTimeoutSec
                    }
                    catch {
                        # Invoke-BoundedProcess throws when the child cannot be
                        # started; Invoke-LoggedStep would turn that into a
                        # generic [FAIL] line, so catch it here and emit the
                        # typed RUNNER_BUILD_LAUNCH_FAILED token with the exact
                        # command and the underlying error.
                        $launchFailed = $true
                        Write-Output ("ERROR: RUNNER_BUILD_LAUNCH_FAILED scope=core: could not start 'cargo build --locked --offline --manifest-path {0}' under toolchain {1}: {2}" -f $runnerManifest, $runnerToolchain, $_.Exception.Message)
                        $global:LASTEXITCODE = 1
                    }
                    finally {
                        if ($hadToolchain) { $env:RUSTUP_TOOLCHAIN = $savedToolchain }
                        else { Remove-Item -LiteralPath Env:RUSTUP_TOOLCHAIN -ErrorAction SilentlyContinue }
                    }
                    if (-not $launchFailed) {
                        if ($buildResult.TimedOut) {
                            Write-Output ("ERROR: RUNNER_BUILD_TIMEOUT scope=core limit={0}s: the sico-runner prerequisite build did not finish in time" -f $RunnerBuildTimeoutSec)
                            $global:LASTEXITCODE = 1
                        }
                        elseif ($buildResult.ExitCode -ne 0) {
                            Write-Output ("ERROR: RUNNER_BUILD_FAILED scope=core exit={0}: sico-runner did not build; re-run 'cargo build --locked --offline --manifest-path {1}' under an MSVC toolchain" -f $buildResult.ExitCode, $runnerManifest)
                            Get-Content -LiteralPath (Join-Path $LogDir 'runner-prereq-build.stderr') -ErrorAction SilentlyContinue |
                                Select-Object -Last 30 | ForEach-Object { Write-Output $_ }
                            $global:LASTEXITCODE = 1
                        }
                        elseif (-not (Test-Path -LiteralPath $builtExe -PathType Leaf)) {
                            Write-Output ("ERROR: PREFLIGHT_SICO_RUNNER_MISSING scope=core: sico-runner debug binary was not produced at {0}" -f $builtExe)
                            Write-Output ("  build it with: cargo build --locked --offline --manifest-path {0} (under an MSVC toolchain)" -f $runnerManifest)
                            $global:LASTEXITCODE = 1
                        }
                        elseif ($builtExe -ne $canonicalExe) {
                            New-Item -ItemType Directory -Force -Path (Split-Path -Parent $canonicalExe) | Out-Null
                            Copy-Item -LiteralPath $builtExe -Destination $canonicalExe -Force
                            Write-Output ("copied runner exe to canonical path: {0}" -f $canonicalExe)
                        }
                    }
                }
                if ($global:LASTEXITCODE -ne 0) { return }
                if (-not (Test-Path -LiteralPath $canonicalExe -PathType Leaf)) {
                    Write-Output ("ERROR: PREFLIGHT_SICO_RUNNER_MISSING scope=core: sico-runner debug binary was not produced at {0}" -f $canonicalExe)
                    Write-Output ("  build it with: cargo build --locked --offline --manifest-path {0} (under an MSVC toolchain)" -f $runnerManifest)
                    $global:LASTEXITCODE = 1
                    return
                }
                $env:SICO_RUNNER = $canonicalExe
                Write-Output ("SICO_RUNNER={0}" -f $canonicalExe)
            }

            Invoke-LoggedStep -Label 'cargo fmt --check' -Action {
                & $cargo fmt --all -- --check
            }
            Invoke-LoggedStep -Label 'cargo clippy' -Action {
                & $cargo clippy --locked --offline --workspace --all-targets --all-features -- -D warnings
            }
            Invoke-LoggedStep -Label 'cargo test (workspace, per-binary bounded)' -Action {
                Invoke-BoundedTestPhase `
                    -Scope 'core' `
                    -Cargo $cargo `
                    -WorkingDir $repoRoot `
                    -PhaseLog (Join-Path $LogDir 'core-test-targets.json') `
                    -BuildStderr (Join-Path $LogDir 'core-test-build.stderr') `
                    -BinLogDir (Join-Path $LogDir 'test-binaries') `
                    -BuildArgs @('test', '--locked', '--offline', '--workspace',
                        '--all-targets', '--all-features', '--no-fail-fast',
                        '--no-run', '--message-format=json') `
                    -HarnessArgs @() `
                    -BuildTimeoutSec $CoreTestBuildTimeoutSec `
                    -RunTimeoutSec $CoreTestTimeoutSec `
                    -Filter $Filter
            }
            Invoke-LoggedStep -Label 'validate-module-boundaries' -Action {
                & (Join-Path $repoRoot 'tools\validate-module-boundaries.ps1')
            }
        }
    }

    if ($Scope -eq 'runner' -and $RunnerPartition -eq 'fast') {
        Write-Output ("VERIFY_OK scope=runner partition=fast excluded=selfhost_compiler log=$logPath")
    }
    elseif ($Scope -eq 'runner' -and $RunnerPartition -eq 'selfhost') {
        Write-Output ("VERIFY_OK scope=runner partition=selfhost log=$logPath")
    }
    else {
        Write-Output ("VERIFY_OK scope=$Scope log=$logPath")
    }
}
finally {
    Pop-Location
}

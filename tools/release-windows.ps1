[CmdletBinding()]
param(
    [string]$Version,
    [string]$RuntimePath,
    [string]$OutputRoot,
    [switch]$AllowDirty,
    [switch]$SkipQualityGates
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Resolve-NativeTool {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Name,
        [string]$PreferredPath
    )

    if ($PreferredPath -and (Test-Path -LiteralPath $PreferredPath -PathType Leaf)) {
        return (Resolve-Path -LiteralPath $PreferredPath).Path
    }
    return (Get-Command $Name -ErrorAction Stop).Source
}

function Get-ToolchainChannel {
    param(
        [Parameter(Mandatory = $true)]
        [string]$RepositoryRoot
    )
    $path = Join-Path $RepositoryRoot 'rust-toolchain.toml'
    $text = Get-Content -Raw -LiteralPath $path
    if ($text -notmatch '(?m)^channel\s*=\s*"([^"]+)"') {
        throw 'PREFLIGHT_TOOLCHANNEL_CHANNEL_MISSING: rust-toolchain.toml has no [toolchain] channel'
    }
    return $Matches[1]
}

function Resolve-GateToolchain {
    <#
    Resolves the ONE toolchain the whole release gate must use. The repo pins a
    channel (rust-toolchain.toml) without a host suffix; the release contract is
    GNU (x86_64-pc-windows-gnu), so the toolchain is <channel>-<targetTriple>.
    The name is resolved the way rustup resolves it, then its host triple is
    probed with `rustup run` so a missing toolchain or a non-GNU host is a typed
    refusal instead of an ambient-toolchain build. The caller must set
    $env:RUSTUP_TOOLCHAIN to the returned name so the gate process and every
    child verify scope use the same toolchain.
    #>
    param(
        [Parameter(Mandatory = $true)]
        [string]$Channel,
        [Parameter(Mandatory = $true)]
        [string]$TargetTriple
    )
    $rustup = Resolve-NativeTool -Name 'rustup' -PreferredPath (Join-Path $HOME '.cargo\bin\rustup.exe')
    $toolchain = if ($Channel -match '-') { $Channel } else { "$Channel-$TargetTriple" }
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & $rustup which --toolchain $toolchain rustc 2>&1 | Out-Null
    $installedExit = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    if ($installedExit -ne 0) {
        throw "PREFLIGHT_TOOLCHAIN_MISSING toolchain=$toolchain fix='rustup toolchain install $toolchain'"
    }
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $runLines = @(& $rustup run $toolchain rustc -vV 2>&1)
    $runExit = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    $hostLine = @($runLines | Where-Object { $_ -match '^host:' } | Select-Object -First 1)
    $hostTriple = if ($hostLine) { ($hostLine -replace '^host:\s*', '').Trim() } else { 'unknown' }
    if ($runExit -ne 0 -or $hostTriple -cne $TargetTriple) {
        throw "PREFLIGHT_TOOLCHAIN_HOST_MISMATCH toolchain=$toolchain expected=$TargetTriple actual=$hostTriple"
    }
    return $toolchain
}

function Test-GnuCCompiler {
    <#
    Probes the GNU C toolchain the GNU target needs for cc-rs: `ring` via
    sico-http-provider in the core workspace and `wasmtime` in the runner
    workspace both compile C through cc-rs. gcc must actually compile a C source
    (rustup's self-contained gcc is a linker only, not a C compiler), and
    dlltool must actually create an import library (rustup's self-contained
    dlltool fails with CreateProcess when rustc invokes it). Returns $null when
    the toolchain is usable, otherwise a single typed token naming exactly what
    is missing or broken. Never throws.
    #>
    $gcc = $null
    if ($env:SICO_MINGW_BIN) {
        $candidate = Join-Path $env:SICO_MINGW_BIN 'gcc.exe'
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { $gcc = $candidate }
    }
    if (-not $gcc) {
        $cmd = Get-Command gcc.exe -ErrorAction SilentlyContinue
        if ($cmd) { $gcc = $cmd.Source }
    }
    if (-not $gcc) {
        return "PREFLIGHT_GNU_C_MISSING tool=gcc.exe fix='install MinGW-w64 (gcc), add its bin to PATH, or set SICO_MINGW_BIN'"
    }
    $probeDir = Join-Path ([IO.Path]::GetTempPath()) ("sico-gnu-c-probe-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $probeDir -Force | Out-Null
    try {
        $src = Join-Path $probeDir 'probe.c'
        [IO.File]::WriteAllText($src, 'int main(void) { return 0; }', [Text.Encoding]::ASCII)
        $obj = Join-Path $probeDir 'probe.o'
        $prevEap = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        & $gcc -c $src -o $obj 2>&1 | Out-Null
        $gccExit = $LASTEXITCODE
        $ErrorActionPreference = $prevEap
        if ($gccExit -ne 0 -or -not (Test-Path -LiteralPath $obj -PathType Leaf)) {
            return "PREFLIGHT_GNU_C_BROKEN tool=gcc.exe detail='cc-rs needs a real C compiler; rustup self-contained gcc is a linker only' gcc=$gcc"
        }
    }
    finally {
        Remove-Item -LiteralPath $probeDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    $dlltool = $null
    if ($env:SICO_MINGW_BIN) {
        $candidate = Join-Path $env:SICO_MINGW_BIN 'dlltool.exe'
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { $dlltool = $candidate }
    }
    if (-not $dlltool) {
        $cmd = Get-Command dlltool.exe -ErrorAction SilentlyContinue
        if ($cmd) { $dlltool = $cmd.Source }
    }
    if (-not $dlltool) {
        return "PREFLIGHT_GNU_C_MISSING tool=dlltool.exe fix='install MinGW-w64 (binutils), add its bin to PATH, or set SICO_MINGW_BIN'"
    }
    $probeDir2 = Join-Path ([IO.Path]::GetTempPath()) ("sico-gnu-dlltool-probe-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $probeDir2 -Force | Out-Null
    try {
        $def = Join-Path $probeDir2 'probe.def'
        [IO.File]::WriteAllText($def, "LIBRARY probe.dll`r`nEXPORTS`r`n  probe_func`r`n", [Text.Encoding]::ASCII)
        $lib = Join-Path $probeDir2 'probe.lib'
        $prevEap = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        & $dlltool -d $def -l $lib -D probe.dll 2>&1 | Out-Null
        $dllExit = $LASTEXITCODE
        $ErrorActionPreference = $prevEap
        if ($dllExit -ne 0 -or -not (Test-Path -LiteralPath $lib -PathType Leaf)) {
            return "PREFLIGHT_GNU_C_BROKEN tool=dlltool.exe detail='dlltool could not create an import library (rustup self-contained dlltool fails at CreateProcess)' dlltool=$dlltool"
        }
    }
    finally {
        Remove-Item -LiteralPath $probeDir2 -Recurse -Force -ErrorAction SilentlyContinue
    }
    return $null
}

function Invoke-Checked {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Executable,
        [Parameter(Mandatory = $true)]
        [AllowEmptyCollection()]
        [string[]]$Arguments,
        [Parameter(Mandatory = $true)]
        [string]$Description
    )

    Write-Host "==> $Description"
    & $Executable @Arguments
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 0) {
        throw "$Description failed with exit code $exitCode"
    }
}

function Invoke-VerificationScope {
    param(
        [string]$Scope,
        [string]$Toolchain,
        [string]$RepositoryRoot
    )
    $verify = Join-Path $RepositoryRoot 'tools\verify.ps1'
    # -Toolchain is passed explicitly so verify.ps1 pins the gate toolchain on
    # every scope. Without it verify.ps1's core scope REMOVES RUSTUP_TOOLCHAIN
    # (verify.ps1:614-616), so the scope silently falls back to the
    # rust-toolchain.toml default and builds MSVC while the release manifest
    # claims GNU (M81 evidence). The explicit flag is what keeps them identical.
    $output = @(& $verify -Scope $Scope -Toolchain $Toolchain)
    $exitCode = $LASTEXITCODE
    $output | ForEach-Object { Write-Host $_ }
    if ($exitCode -ne 0) { throw "verification scope '$Scope' failed with exit code $exitCode" }
    $summary = $output | Where-Object { $_ -match 'VERIFY_OK .*log=(\S+)' } | Select-Object -Last 1
    if (-not $summary -or $summary -notmatch 'VERIFY_OK .*log=(\S+)') {
        throw "verification scope '$Scope' did not report a log path"
    }
    $logPath = $Matches[1]
    # Record the rustc host the scope actually ran under, probed AFTER the scope
    # finished. If a scope silently fell back to the rust-toolchain.toml default
    # (MSVC on this host) the host probed here reveals it, and the gate refuses
    # instead of writing a manifest that claims GNU while the artifacts are MSVC.
    $rustc = Resolve-NativeTool -Name 'rustc' -PreferredPath (Join-Path $HOME '.cargo\bin\rustc.exe')
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $hostLine = @(& $rustc -vV 2>&1 | Where-Object { $_ -match '^host:' } | Select-Object -First 1)
    $ErrorActionPreference = $prevEap
    $toolchainHost = if ($hostLine) { ($hostLine -replace '^host:\s*', '').Trim() } else { 'unknown' }
    return [ordered]@{
        scope = $Scope
        exitCode = $exitCode
        logPath = $logPath
        logSha256 = (Get-FileHash -LiteralPath $logPath -Algorithm SHA256).Hash.ToLowerInvariant()
        toolchainHost = $toolchainHost
    }
}

function Assert-SafeChildPath {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Parent,
        [Parameter(Mandatory = $true)]
        [string]$Child
    )

    $parentPath = [IO.Path]::GetFullPath($Parent).TrimEnd('\') + '\'
    $childPath = [IO.Path]::GetFullPath($Child)
    if (-not $childPath.StartsWith($parentPath, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Path must stay under '$Parent': $childPath"
    }
    if ($childPath.TrimEnd('\') -eq $parentPath.TrimEnd('\')) {
        throw "Refusing to operate on parent directory itself: $childPath"
    }
}

function Reset-Directory {
    param(
        [Parameter(Mandatory = $true)]
        [string]$SafeParent,
        [Parameter(Mandatory = $true)]
        [string]$Path
    )

    Assert-SafeChildPath -Parent $SafeParent -Child $Path
    if (Test-Path -LiteralPath $Path) {
        Remove-Item -LiteralPath $Path -Recurse -Force
    }
    New-Item -ItemType Directory -Path $Path | Out-Null
}

function Get-AssetRecord {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Path,
        [Parameter(Mandatory = $true)]
        [string]$Role
    )

    $file = Get-Item -LiteralPath $Path
    return [ordered]@{
        name = $file.Name
        role = $Role
        bytes = $file.Length
        sha256 = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    }
}

function New-DeterministicZip {
    param(
        [Parameter(Mandatory = $true)]
        [string]$SourceRoot,
        [Parameter(Mandatory = $true)]
        [string]$Destination
    )

    Add-Type -AssemblyName System.IO.Compression
    if (Test-Path -LiteralPath $Destination) {
        Remove-Item -LiteralPath $Destination -Force
    }
    $rootPrefix = [IO.Path]::GetFullPath($SourceRoot).TrimEnd('\') + '\'
    $fixedTime = [DateTimeOffset]::new(1980, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
    $entries = New-Object 'System.Collections.Generic.List[object]'
    foreach ($file in @(Get-ChildItem -LiteralPath $SourceRoot -Recurse -File)) {
        $relative = $file.FullName.Substring($rootPrefix.Length).Replace('\', '/')
        $entries.Add([pscustomobject]@{
            Relative = $relative
            FullName = $file.FullName
        })
    }
    $sorted = @($entries.ToArray())
    [Array]::Sort($sorted, [System.Comparison[object]]{
        param($a, $b)
        [StringComparer]::Ordinal.Compare($a.Relative, $b.Relative)
    })

    $stream = [IO.File]::Open($Destination, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
    $archive = $null
    try {
        $archive = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create, $true)
        foreach ($item in $sorted) {
            $entry = $archive.CreateEntry($item.Relative, [IO.Compression.CompressionLevel]::Optimal)
            $entry.LastWriteTime = $fixedTime
            $input = [IO.File]::OpenRead($item.FullName)
            $output = $entry.Open()
            try {
                $input.CopyTo($output)
            } finally {
                $output.Dispose()
                $input.Dispose()
            }
        }
    } finally {
        if ($archive) { $archive.Dispose() }
        $stream.Dispose()
    }
}

function Copy-PayloadDocs {
    param(
        [Parameter(Mandatory = $true)]
        [string]$TargetRoot,
        [Parameter(Mandatory = $true)]
        [string]$DocsDestDir,
        [Parameter(Mandatory = $true)]
        [string]$DocsSourceDir
    )

    # Ship the full bilingual user-guide into the payload docs directory so that the language
    # switcher on line 1 of every guide and every in-guide cross-reference resolves inside the
    # payload. The docs are then rewritten (links that leave the shipped docs directory point at
    # the bundled SOURCE-REPOSITORY.md note) and validated so no relative link dangles.
    New-Item -ItemType Directory -Path $DocsDestDir -Force | Out-Null
    $userGuideFiles = @(Get-ChildItem -LiteralPath $DocsSourceDir -File -Filter '*.md' | Sort-Object Name)
    if ($userGuideFiles.Count -eq 0) {
        throw "No user-guide docs found in $DocsSourceDir"
    }
    foreach ($file in $userGuideFiles) {
        Copy-Item -LiteralPath $file.FullName -Destination $DocsDestDir
    }
    Write-Host "==> validate payload docs links ($(Split-Path -Leaf $TargetRoot))"
    & (Join-Path $PSScriptRoot 'validate-payload-docs.ps1') -DocsDir $DocsDestDir -PayloadRoot $TargetRoot -Rewrite
    if ($LASTEXITCODE -ne 0) { throw "payload docs validation failed with exit code $LASTEXITCODE" }
}

$repositoryRoot = (Resolve-Path (Split-Path -Parent $PSScriptRoot)).Path
$cargo = Resolve-NativeTool -Name 'cargo' -PreferredPath (Join-Path $HOME '.cargo/bin/cargo.exe')
$rustc = Resolve-NativeTool -Name 'rustc' -PreferredPath (Join-Path $HOME '.cargo/bin/rustc.exe')
$git = Resolve-NativeTool -Name 'git'

Push-Location $repositoryRoot
try {
    $status = @(& $git status --porcelain=v1 --untracked-files=all)
    if ($LASTEXITCODE -ne 0) {
        throw 'git status failed'
    }
    $dirty = $status.Count -ne 0
    if ($dirty -and -not $AllowDirty) {
        throw "Release requires a clean worktree. Commit or stash these changes first:`n$($status -join "`n")"
    }

    $metadataText = (& $cargo metadata --format-version 1 --locked --offline) -join "`n"
    if ($LASTEXITCODE -ne 0) {
        throw 'cargo metadata failed'
    }
    $metadata = $metadataText | ConvertFrom-Json
    $releasePackageNames = @(
        'sico-cli',
        'sico-app-cli',
        'sico-language-server',
        'sico-ai-tools',
        'sico-registry-server'
    )
    $releasePackages = @($metadata.packages | Where-Object { $releasePackageNames -contains $_.name })
    if ($releasePackages.Count -ne $releasePackageNames.Count) {
        throw 'Cargo metadata is missing one or more release packages'
    }
    $workspaceVersions = @($releasePackages.version | Sort-Object -Unique)
    if ($workspaceVersions.Count -ne 1) {
        throw "Release package versions disagree: $($workspaceVersions -join ', ')"
    }
    $workspaceVersion = [string]$workspaceVersions[0]

    if ([string]::IsNullOrWhiteSpace($Version)) {
        $Version = $workspaceVersion
    }
    $Version = $Version.Trim()
    if ($Version.StartsWith('v', [StringComparison]::OrdinalIgnoreCase)) {
        $Version = $Version.Substring(1)
    }
    if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$') {
        throw "Version is not canonical SemVer: $Version"
    }
    if ($Version -cne $workspaceVersion) {
        throw "Requested version '$Version' does not match Cargo workspace version '$workspaceVersion'"
    }

    $targetTriple = 'x86_64-pc-windows-gnu'
    # Resolve the ONE toolchain the gate uses and pin it on the gate process, so
    # no phase (verification scope, release build) can silently fall back to the
    # rust-toolchain.toml default while the manifest claims GNU. strategy-review-
    # replan-v1 section 9 keeps GNU authoritative; MSVC evidence must be named
    # separately, so an ambient MSVC build is a refusal here, not a fallback.
    $toolchainChannel = Get-ToolchainChannel -RepositoryRoot $repositoryRoot
    $gateToolchain = Resolve-GateToolchain -Channel $toolchainChannel -TargetTriple $targetTriple
    $env:RUSTUP_TOOLCHAIN = $gateToolchain
    $rustcVersion = @(& $rustc -vV)
    if ($LASTEXITCODE -ne 0) {
        throw 'rustc -vV failed'
    }
    if (-not ($rustcVersion -match "^host: $([regex]::Escape($targetTriple))$")) {
        $actualHost = @($rustcVersion | Where-Object { $_ -match '^host:' } | Select-Object -First 1)
        throw "PREFLIGHT_TOOLCHAIN_HOST_MISMATCH toolchain=$gateToolchain expected=$targetTriple actual=$actualHost"
    }
    $cargoVersion = (@(& $cargo --version) -join "`n").Trim()
    if ($LASTEXITCODE -ne 0) { throw 'cargo --version failed' }

    $commit = ((& $git rev-parse HEAD) -join '').Trim()
    if ($LASTEXITCODE -ne 0 -or $commit -notmatch '^[0-9a-f]{40}$') {
        throw 'Unable to resolve the release commit'
    }
    $commitDateText = ((& $git show -s --format=%cI HEAD) -join '').Trim()
    $created = [DateTimeOffset]::Parse($commitDateText).UtcDateTime.ToString('yyyy-MM-ddTHH:mm:ssZ')
    $tag = "v$Version"
    $channel = if ($Version.Contains('-')) { 'preview' } else { 'stable' }

    # Typed GNU C preflight: the GNU target needs a real C compiler and a working
    # dlltool for cc-rs (ring via sico-http-provider in the core workspace,
    # wasmtime in the runner workspace). No release package depends on either, so
    # the check is mandatory only while the verification scopes run; with
    # -SkipQualityGates it is informational and the release build proceeds.
    $gnuCError = Test-GnuCCompiler
    if ($gnuCError) {
        if ($SkipQualityGates) {
            Write-Host "==> WARNING: $gnuCError (proceeding: quality gates skipped, release packages do not compile C)"
        }
        else {
            throw $gnuCError
        }
    }

    $verification = @()
    if (-not $SkipQualityGates) {
        # Cold-tree prerequisite: the sico-cli integration tests resolve the runner
        # from runner/sico-runner/target/debug/sico-runner.exe and fail with
        # "sico-runner executable not found" on a fresh worktree, while the runner
        # scope that would build it runs AFTER core (M81 evidence). Build the
        # debug binary here and export SICO_RUNNER so the core scope -- and the
        # script smoke below -- finds it regardless of worktree freshness.
        $runnerManifest = Join-Path $repositoryRoot 'runner\sico-runner\Cargo.toml'
        $runnerExe = Join-Path $repositoryRoot 'runner\sico-runner\target\debug\sico-runner.exe'
        if (-not (Test-Path -LiteralPath $runnerExe -PathType Leaf)) {
            Invoke-Checked -Executable $cargo -Arguments @(
                'build', '--locked', '--offline', '--manifest-path', $runnerManifest
            ) -Description 'build sico-runner debug binary (cold-tree prerequisite for the core scope)'
        }
        if (-not (Test-Path -LiteralPath $runnerExe -PathType Leaf)) {
            throw "PREFLIGHT_SICO_RUNNER_MISSING: sico-runner debug binary was not produced at $runnerExe"
        }
        if ([string]::IsNullOrWhiteSpace($env:SICO_RUNNER)) {
            $env:SICO_RUNNER = $runnerExe
        }
        foreach ($scope in 'core', 'runner', 'ui', 'docs', 'match') {
            Write-Host "==> unified verification scope: $scope"
            $verification += Invoke-VerificationScope -Scope $scope -Toolchain $gateToolchain -RepositoryRoot $repositoryRoot
        }
        # Last belt: every scope must have run under the GNU host the manifest
        # will claim. A scope that drifted to another host is a typed refusal
        # here, never a silent target mismatch on the artifact.
        foreach ($entry in $verification) {
            if ($entry.toolchainHost -cne $targetTriple) {
                throw "VERIFICATION_TOOLCHAIN_MISMATCH scope=$($entry.scope) expected=$targetTriple actual=$($entry.toolchainHost)"
            }
        }
    }

    Invoke-Checked -Executable $cargo -Arguments @(
        'build', '--locked', '--offline', '--release',
        '-p', 'sico-cli',
        '-p', 'sico-app-cli',
        '-p', 'sico-language-server',
        '-p', 'sico-ai-tools',
        '-p', 'sico-mcp-server',
        '-p', 'sico-registry-server',
        '-p', 'sico-desktop-host'
    ) -Description 'build Windows release tools'

    $runnerReleaseManifest = Join-Path $repositoryRoot 'runner\sico-runner\Cargo.toml'
    Invoke-Checked -Executable $cargo -Arguments @(
        'build', '--locked', '--offline', '--release',
        '--manifest-path', $runnerReleaseManifest
    ) -Description 'build Windows sico-runner release'

    $releaseBin = Join-Path $repositoryRoot 'target/release'
    $binaryNames = @(
        'sico.exe',
        'sico-app.exe',
        'sico-lsp.exe',
        'sico-ai-tool.exe',
        'sico-mcp-server.exe',
        'sico-registry.exe',
        'sico-desktop-host.exe',
        'sico-desktop-launcher.exe'
    )
    foreach ($binaryName in $binaryNames) {
        $binaryPath = Join-Path $releaseBin $binaryName
        if (-not (Test-Path -LiteralPath $binaryPath -PathType Leaf)) {
            throw "Release binary is missing: $binaryPath"
        }
    }
    $runnerReleaseBin = Join-Path $repositoryRoot 'runner\sico-runner\target\release\sico-runner.exe'
    if (-not (Test-Path -LiteralPath $runnerReleaseBin -PathType Leaf)) {
        throw "Release binary is missing: $runnerReleaseBin"
    }

    if ($RuntimePath) {
        $resolvedRuntime = (Resolve-Path -LiteralPath $RuntimePath -ErrorAction Stop).Path
    } else {
        $runtimeOutput = @(& (Join-Path $PSScriptRoot 'ensure-wasmtime.ps1') -RepositoryRoot $repositoryRoot)
        $resolvedRuntime = [string]$runtimeOutput[-1]
    }
    if (-not (Test-Path -LiteralPath $resolvedRuntime -PathType Leaf)) {
        throw "Wasmtime Runtime is missing: $resolvedRuntime"
    }
    $runtimeVersionOutput = ((& $resolvedRuntime --version) -join "`n").Trim()
    if ($LASTEXITCODE -ne 0 -or $runtimeVersionOutput -notmatch '^wasmtime 46\.0\.1\b') {
        throw "Expected Wasmtime 46.0.1, got: $runtimeVersionOutput"
    }
    $runtimeDirectory = Split-Path -Parent $resolvedRuntime
    $runtimeLicense = Join-Path $runtimeDirectory 'LICENSE'
    if (-not (Test-Path -LiteralPath $runtimeLicense -PathType Leaf)) {
        throw "Wasmtime license is missing beside the Runtime: $runtimeLicense"
    }

    $packagingRoot = Join-Path $repositoryRoot "target/release-packaging/$tag"
    Reset-Directory -SafeParent (Join-Path $repositoryRoot 'target') -Path $packagingRoot
    $smokeRoot = Join-Path $packagingRoot 'smoke'
    New-Item -ItemType Directory -Path $smokeRoot | Out-Null
    $smokeSource = Join-Path $smokeRoot 'scalar-main.sico'
    $smokeComponent = Join-Path $smokeRoot 'scalar-main.component.wasm'
    $smokePackage = Join-Path $smokeRoot 'scalar-main.sapp'
    $scriptSmokeSource = Join-Path $smokeRoot 'checked-add-script.sico'
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    # Smoke 1 (app-host path): the scalar component shape sico-app run drives
    # today via `wasmtime --invoke main()`. The only main shape the current
    # language still emits is Unit/Bool (bare `main() returns Int` and
    # unchecked `+` are E2001 since RFC-0044).
    $scalarProgram = @'
function main() returns Bool:
  return I64.equal(I64.literal(1), I64.literal(1))
end function
'@
    [IO.File]::WriteAllText($smokeSource, ($scalarProgram -replace "`n", "`r`n") + "`r`n", $utf8NoBom)
    # Smoke 2 (script path): script-v0 shape with checked I64 arithmetic,
    # executed through sico run / sico-runner.
    $scriptProgram = @'
record ScriptInput:
  field arguments: List[Text]
  field stdin: Bytes
end record

record ScriptOutput:
  field stdout: Bytes
  field stderr: Bytes
  field exit_code: I64
end record

enum ScriptErrorCode:
  case InvalidInput
  case ResourceLimit
  case DomainError
  case Cancelled
end enum

record ScriptError:
  field code: ScriptErrorCode
  field message: Text
end record

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match I64.checked_add(I64.literal(1), I64.literal(2)):
    case ok(sum):
      return ok(ScriptOutput(stdout: sico.text.encode(sico.i64.to_text(sum)), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
    case error(_):
      return error(ScriptError(code: ScriptErrorCode.DomainError, message: "overflow"))
  end match
end function
'@
    [IO.File]::WriteAllText($scriptSmokeSource, ($scriptProgram -replace "`n", "`r`n") + "`r`n", $utf8NoBom)

    $sico = Join-Path $releaseBin 'sico.exe'
    $sicoApp = Join-Path $releaseBin 'sico-app.exe'
    Invoke-Checked -Executable $sico -Arguments @('build', '-o', $smokeComponent, $smokeSource) -Description 'compile scalar smoke program'
    Invoke-Checked -Executable $sicoApp -Arguments @(
        'pack', '--app-id', 'dev.sico.release-smoke', '--app-version', $Version,
        '-o', $smokePackage, $smokeComponent
    ) -Description 'package scalar smoke program'
    $smokeOutput = @(& $sicoApp run --allow-unsigned-dev --runtime $resolvedRuntime $smokePackage)
    $smokeExitCode = $LASTEXITCODE
    $smokeResult = ($smokeOutput -join "`n").Trim()
    if ($smokeExitCode -ne 0 -or $smokeResult -cne 'true') {
        throw "Release scalar smoke failed: exit=$smokeExitCode output='$smokeResult'"
    }
    Write-Host '==> release smoke (app-host scalar) result: true'

    $previousSicoRunner = $env:SICO_RUNNER
    try {
        if ([string]::IsNullOrWhiteSpace($env:SICO_RUNNER)) {
            $runnerCandidates = @(
                (Join-Path $repositoryRoot 'runner\sico-runner\target\release\sico-runner.exe'),
                (Join-Path $repositoryRoot 'runner\sico-runner\target\debug\sico-runner.exe')
            )
            foreach ($candidate in $runnerCandidates) {
                if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                    $env:SICO_RUNNER = $candidate
                    break
                }
            }
        }
        $scriptOutput = @("" | & $sico run $scriptSmokeSource)
        $scriptExitCode = $LASTEXITCODE
    } finally {
        $env:SICO_RUNNER = $previousSicoRunner
    }
    $scriptResult = ($scriptOutput -join "`n").Trim()
    if ($scriptExitCode -ne 0 -or $scriptResult -cne '3') {
        throw "Release script smoke failed: exit=$scriptExitCode output='$scriptResult'"
    }
    Write-Host '==> release smoke (script checked-add) result: 3'

    if (-not $OutputRoot) {
        $OutputRoot = Join-Path $repositoryRoot 'dist'
    } elseif (-not [IO.Path]::IsPathRooted($OutputRoot)) {
        $OutputRoot = Join-Path $repositoryRoot $OutputRoot
    }
    $OutputRoot = [IO.Path]::GetFullPath($OutputRoot)
    Assert-SafeChildPath -Parent $repositoryRoot -Child $OutputRoot
    New-Item -ItemType Directory -Force -Path $OutputRoot | Out-Null
    $releaseOutput = Join-Path $OutputRoot $tag
    Reset-Directory -SafeParent $OutputRoot -Path $releaseOutput

    $compilerPayload = Join-Path $packagingRoot 'compiler-payload'
    $sdkPayload = Join-Path $packagingRoot 'sdk-payload'
    New-Item -ItemType Directory -Path (Join-Path $compilerPayload 'bin') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $compilerPayload 'docs') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $sdkPayload 'bin') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $sdkPayload 'runtime') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $sdkPayload 'docs') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $sdkPayload 'ai') -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $sdkPayload 'licenses') -Force | Out-Null

    Copy-Item -LiteralPath $sico -Destination (Join-Path $compilerPayload 'bin')
    Copy-Item -LiteralPath (Join-Path $repositoryRoot 'LICENSE') -Destination $compilerPayload
    Copy-PayloadDocs -TargetRoot $compilerPayload -DocsDestDir (Join-Path $compilerPayload 'docs') -DocsSourceDir (Join-Path $repositoryRoot 'docs/user-guide')

    foreach ($binaryName in $binaryNames) {
        Copy-Item -LiteralPath (Join-Path $releaseBin $binaryName) -Destination (Join-Path $sdkPayload 'bin')
    }
    Copy-Item -LiteralPath $runnerReleaseBin -Destination (Join-Path $sdkPayload 'bin/sico-runner.exe')
    $aiKitDir = Join-Path $PSScriptRoot 'installer\ai-kit'
    if (Test-Path -LiteralPath $aiKitDir -PathType Container) {
        Copy-Item -Path (Join-Path $aiKitDir '*') -Destination (Join-Path $sdkPayload 'ai') -Recurse -Force
    }
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'sico-dev.ps1') -Destination (Join-Path $sdkPayload 'bin')
    $cmdLauncher = @(
        '@echo off',
        'powershell.exe -NoProfile -File "%~dp0sico-dev.ps1" %*',
        'exit /b %ERRORLEVEL%'
    ) -join "`r`n"
    [IO.File]::WriteAllText((Join-Path $sdkPayload 'bin/sico-dev.cmd'), "$cmdLauncher`r`n", [Text.Encoding]::ASCII)
    Copy-Item -LiteralPath $resolvedRuntime -Destination (Join-Path $sdkPayload 'runtime/wasmtime.exe')
    Copy-Item -LiteralPath (Join-Path $repositoryRoot 'assets/desktop/sico-file.ico') -Destination (Join-Path $sdkPayload 'bin/sico-file.ico')
    Copy-Item -LiteralPath (Join-Path $repositoryRoot 'LICENSE') -Destination $sdkPayload
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'install-windows.ps1') -Destination $sdkPayload
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'install-windows.cmd') -Destination $sdkPayload
    Copy-Item -LiteralPath $runtimeLicense -Destination (Join-Path $sdkPayload 'licenses/WASMTIME-LICENSE')
    Copy-PayloadDocs -TargetRoot $sdkPayload -DocsDestDir (Join-Path $sdkPayload 'docs') -DocsSourceDir (Join-Path $repositoryRoot 'docs/user-guide')

    $compilerReadme = @(
        "Sico compiler $Version ($targetTriple)",
        '',
        'Add the bin directory to PATH, then run:',
        '  sico --version',
        '  sico check hello.sico',
        '  sico build hello.sico',
        '',
        "Commit: $commit",
        'Code signing: unsigned development release'
    ) -join "`r`n"
    [IO.File]::WriteAllText((Join-Path $compilerPayload 'README.txt'), "$compilerReadme`r`n", $utf8NoBom)

    $sdkReadme = @(
        "Sico SDK $Version ($targetTriple)",
        '',
        'Install for the current user and add the bin directory to PATH:',
        '  .\install-windows.cmd',
        '',
        'Open a new terminal, then run:',
        '  sico --version',
        '  sico-app dev hello.sico',
        '',
        'The SDK contains compiler, runner, application CLI, desktop host/launcher,',
        'LSP, AI tool, MCP server, registry server, AI guide/skills (ai/AI-GUIDE.md),',
        'and the verified Wasmtime 46.0.1 Runtime.',
        '',
        "Commit: $commit",
        'Code signing: unsigned development release'
    ) -join "`r`n"
    [IO.File]::WriteAllText((Join-Path $sdkPayload 'README.txt'), "$sdkReadme`r`n", $utf8NoBom)

    $thirdPartyNotice = @(
        'Third-party notices',
        '',
        'The Sico SDK redistributes Wasmtime 46.0.1 from the Bytecode Alliance.',
        'Its license is included at licenses/WASMTIME-LICENSE.',
        'Source: https://github.com/bytecodealliance/wasmtime',
        '',
        'Cargo dependency licenses are recorded in SBOM.spdx.json.'
    ) -join "`r`n"
    [IO.File]::WriteAllText((Join-Path $sdkPayload 'THIRD-PARTY-NOTICES.txt'), "$thirdPartyNotice`r`n", $utf8NoBom)

    $compilerArchiveName = "sico-compiler-$tag-$targetTriple.zip"
    $sdkArchiveName = "sico-sdk-$tag-$targetTriple.zip"
    $setupName = "sico-init-$tag-$targetTriple.exe"
    $compilerArchive = Join-Path $releaseOutput $compilerArchiveName
    $sdkArchive = Join-Path $releaseOutput $sdkArchiveName
    $setupPath = Join-Path $releaseOutput $setupName
    Write-Host '==> create release archives'
    New-DeterministicZip -SourceRoot $compilerPayload -Destination $compilerArchive
    New-DeterministicZip -SourceRoot $sdkPayload -Destination $sdkArchive

    $extractRoot = Join-Path $packagingRoot 'extracted-sdk'
    New-Item -ItemType Directory -Path $extractRoot | Out-Null
    Expand-Archive -LiteralPath $sdkArchive -DestinationPath $extractRoot
    $extractedSico = Join-Path $extractRoot 'bin/sico.exe'
    $extractedApp = Join-Path $extractRoot 'bin/sico-app.exe'
    $extractedVersion = ((& $extractedSico --version) -join "`n").Trim()
    if ($LASTEXITCODE -ne 0 -or $extractedVersion -cne "sico $Version") {
        throw "Extracted compiler version check failed: $extractedVersion"
    }
    $extractedSmokeOutput = @(& $extractedApp dev $smokeSource)
    $extractedSmokeExitCode = $LASTEXITCODE
    $extractedSmokeResult = ($extractedSmokeOutput -join "`n").Trim()
    if ($extractedSmokeExitCode -ne 0 -or $extractedSmokeResult -cne 'true') {
        throw "Extracted SDK smoke failed: exit=$extractedSmokeExitCode output='$extractedSmokeResult'"
    }
    Write-Host '==> extracted SDK smoke result: true'

    & (Join-Path $PSScriptRoot 'internal/package-windows-installer.ps1') `
        -SdkArchive $sdkArchive `
        -Version $Version `
        -OutputPath $setupPath `
        -WorkDirectory (Join-Path $packagingRoot 'windows-installer')

    $packageIdMap = @{}
    $sbomPackages = @()
    $packageIndex = 0
    foreach ($package in @($metadata.packages | Sort-Object name, version, id)) {
        $packageIndex += 1
        $safeName = ([string]$package.name) -replace '[^A-Za-z0-9.-]', '-'
        $spdxId = "SPDXRef-Package-$packageIndex-$safeName"
        $packageIdMap[[string]$package.id] = $spdxId
        $downloadLocation = 'NOASSERTION'
        if ($package.source -and ([string]$package.source).StartsWith('registry+')) {
            $downloadLocation = "https://crates.io/crates/$($package.name)/$($package.version)"
        }
        $declaredLicense = if ($package.license) { [string]$package.license } else { 'NOASSERTION' }
        $sbomPackages += [ordered]@{
            name = [string]$package.name
            SPDXID = $spdxId
            versionInfo = [string]$package.version
            downloadLocation = $downloadLocation
            filesAnalyzed = $false
            licenseConcluded = 'NOASSERTION'
            licenseDeclared = $declaredLicense
            copyrightText = 'NOASSERTION'
        }
    }
    $relationships = @()
    foreach ($package in $releasePackages) {
        $relationships += [ordered]@{
            spdxElementId = 'SPDXRef-DOCUMENT'
            relationshipType = 'DESCRIBES'
            relatedSpdxElement = $packageIdMap[[string]$package.id]
        }
    }
    foreach ($node in @($metadata.resolve.nodes)) {
        $sourceId = $packageIdMap[[string]$node.id]
        foreach ($dependency in @($node.deps)) {
            $targetId = $packageIdMap[[string]$dependency.pkg]
            if ($sourceId -and $targetId) {
                $relationships += [ordered]@{
                    spdxElementId = $sourceId
                    relationshipType = 'DEPENDS_ON'
                    relatedSpdxElement = $targetId
                }
            }
        }
    }
    $sbom = [ordered]@{
        spdxVersion = 'SPDX-2.3'
        dataLicense = 'CC0-1.0'
        SPDXID = 'SPDXRef-DOCUMENT'
        name = "Sico SDK $Version $targetTriple"
        documentNamespace = "https://github.com/ImmortalWing/sico/releases/tag/$tag/sbom/$commit"
        creationInfo = [ordered]@{
            created = $created
            creators = @('Tool: tools/release-windows.ps1')
        }
        packages = $sbomPackages
        relationships = $relationships
    }
    $sbomPath = Join-Path $releaseOutput 'SBOM.spdx.json'
    [IO.File]::WriteAllText($sbomPath, (($sbom | ConvertTo-Json -Depth 100) + "`n"), $utf8NoBom)

    & (Join-Path $PSScriptRoot 'package-registry-origin.ps1') -OutputRoot $releaseOutput
    if ($LASTEXITCODE -ne 0) {
        throw 'registry origin bundle failed'
    }
    $registryArchiveName = "sico-registry-origin-$tag-$targetTriple.zip"
    $registryArchive = Join-Path $releaseOutput $registryArchiveName
    $registryManifestPath = Join-Path $releaseOutput 'registry-origin-manifest.json'
    if (-not (Test-Path -LiteralPath $registryArchive -PathType Leaf) -or
        -not (Test-Path -LiteralPath $registryManifestPath -PathType Leaf)) {
        throw 'registry origin bundle assets are missing'
    }

    $compilerAsset = Get-AssetRecord -Path $compilerArchive -Role 'compiler'
    $sdkAsset = Get-AssetRecord -Path $sdkArchive -Role 'sdk'
    $setupAsset = Get-AssetRecord -Path $setupPath -Role 'windows-installer'
    $sbomAsset = Get-AssetRecord -Path $sbomPath -Role 'sbom'
    $registryAsset = Get-AssetRecord -Path $registryArchive -Role 'registry-origin'
    $registryManifestAsset = Get-AssetRecord -Path $registryManifestPath -Role 'registry-origin-manifest'
    $publishable = (-not $dirty) -and (-not $SkipQualityGates)
    $manifest = [ordered]@{
        schema = 'sico.toolchain-release.v1'
        version = $Version
        tag = $tag
        channel = $channel
        commit = $commit
        target = $targetTriple
        created = $created
        publishable = $publishable
        codeSigning = 'unsigned'
        toolchain = [ordered]@{
            name = $gateToolchain
            rustc = ($rustcVersion -join "`n")
            cargo = $cargoVersion
        }
        verification = $verification
        runtime = [ordered]@{
            name = 'wasmtime'
            version = '46.0.1'
            bundledIn = $sdkArchiveName
        }
        checks = [ordered]@{
            cleanWorktree = (-not $dirty)
            qualityGates = (-not $SkipQualityGates)
            gnuCToolchain = if ($gnuCError) { $gnuCError } else { 'present' }
            sourceRuntimeSmoke = $true
            extractedSdkSmoke = $true
        }
        assets = @(
            $compilerAsset,
            $sdkAsset,
            $setupAsset,
            $registryAsset,
            $registryManifestAsset,
            $sbomAsset
        )
    }
    $manifestPath = Join-Path $releaseOutput 'release-manifest.json'
    [IO.File]::WriteAllText($manifestPath, (($manifest | ConvertTo-Json -Depth 20) + "`n"), $utf8NoBom)
    if (-not $SkipQualityGates) {
        & (Join-Path $PSScriptRoot 'validate-release-manifest.ps1') -ManifestPath $manifestPath
    }

    $releaseNotes = @(
        "# Sico $tag",
        '',
        ('- Channel: `{0}`' -f $channel),
        ('- Commit: `{0}`' -f $commit),
        ('- Target: `{0}`' -f $targetTriple),
        '- Runtime: Wasmtime 46.0.1 (SDK bundle)',
        '- Code signing: unsigned development release',
        '',
        '## Assets',
        '',
        ('- `{0}`: compiler only' -f $compilerArchiveName),
        ('- `{0}`: compiler, runner, desktop host/launcher, application tools, LSP, AI tool, MCP server, AI guide/skills and Runtime' -f $sdkArchiveName),
        ('- `{0}`: double-click, offline Windows user installer' -f $setupName),
        ('- `{0}`: bounded read-only registry origin operator bundle' -f $registryArchiveName),
        '- `registry-origin-manifest.json`: operator bundle identity and evidence boundary',
        '- `SHA256SUMS`: exact asset hashes',
        '- `SBOM.spdx.json`: SPDX 2.3 dependency inventory',
        '- `release-manifest.json`: machine-readable release identity and checks',
        '',
        '## Quick start',
        '',
        'Double-click the `sico-init` EXE. After installation, open a new terminal and run:',
        '',
        '```powershell',
        'sico --version',
        'sico-app dev hello.sico',
        '```',
        '',
        'This preview is verified only on Windows x86_64 with the target listed above.'
    ) -join "`n"
    $releaseNotesPath = Join-Path $releaseOutput 'RELEASE-NOTES.md'
    [IO.File]::WriteAllText($releaseNotesPath, "$releaseNotes`n", $utf8NoBom)

    $checksumFiles = @(
        $compilerArchive,
        $sdkArchive,
        $setupPath,
        $registryArchive,
        $registryManifestPath,
        $sbomPath,
        $manifestPath,
        $releaseNotesPath
    ) | Sort-Object { Split-Path -Leaf $_ }
    $checksumLines = foreach ($file in $checksumFiles) {
        $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $(Split-Path -Leaf $file)"
    }
    [IO.File]::WriteAllText(
        (Join-Path $releaseOutput 'SHA256SUMS'),
        (($checksumLines -join "`n") + "`n"),
        [Text.Encoding]::ASCII
    )

    if (-not $publishable) {
        $reasons = @()
        if ($dirty) { $reasons += 'worktree was dirty (-AllowDirty)' }
        if ($SkipQualityGates) { $reasons += 'quality gates were skipped (-SkipQualityGates)' }
        [IO.File]::WriteAllText(
            (Join-Path $releaseOutput 'DO-NOT-PUBLISH.txt'),
            "This build is not publishable: $($reasons -join '; ').`r`n",
            $utf8NoBom
        )
    }

    if (Test-Path -LiteralPath $packagingRoot) {
        Assert-SafeChildPath -Parent (Join-Path $repositoryRoot 'target') -Child $packagingRoot
        Remove-Item -LiteralPath $packagingRoot -Recurse -Force
    }

    Write-Host ''
    Write-Host "RELEASE_WINDOWS_OK version=$Version target=$targetTriple publishable=$($publishable.ToString().ToLowerInvariant())"
    Write-Host "Output: $releaseOutput"
    Get-ChildItem -LiteralPath $releaseOutput | Select-Object Name, Length
} finally {
    Pop-Location
}

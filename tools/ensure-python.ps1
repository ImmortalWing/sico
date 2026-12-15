# M19 support (STEP-0196): the Windows console-control fixtures run a
# stdlib-only Python script (runner/sico-runner/tests/runner.rs). A fresh
# host without a usable Python on PATH failed those tests (registered in
# STEP-0195 §5, corrected in STEP-0196). This script mirrors
# ensure-wasmtime.ps1: reuse an existing interpreter (the `py` launcher first,
# then `python.exe` from PATH, then the pinned copy under target/tooling),
# otherwise download the pinned embeddable CPython with SHA256 verification.
# Prints the path of the resolved interpreter (`py.exe`, `python.exe` or the
# pinned `python.exe`).
param(
    [string]$RepositoryRoot = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path $RepositoryRoot).Path
$version = '3.12.10'
$archiveName = "python-$version-embed-amd64.zip"
$expectedSha256 = '4acbed6dd1c744b0376e3b1cf57ce906f9dc9e95e68824584c8099a63025a3c3'
$tooling = Join-Path $root 'target/tooling'
$directory = Join-Path $tooling "python-$version"
$executable = Join-Path $directory 'python.exe'

function Test-UsablePython([string]$Candidate, [bool]$AllowWindowsApps = $false) {
    if (-not (Test-Path -LiteralPath $Candidate -PathType Leaf)) { return $false }
    # The WindowsApps app-execution alias for `python` is a store-installer
    # stub that writes to stderr and exits non-zero; never trust that path.
    # The `py` launcher legitimately lives under WindowsApps and is functional,
    # so callers may opt in for `py` (validated by the execution test below).
    if (-not $AllowWindowsApps -and $Candidate -like '*\Microsoft\WindowsApps\*') { return $false }
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $Candidate -c "import os, signal, subprocess, sys" 2>&1 | Out-Null
        return ($LASTEXITCODE -eq 0)
    } catch {
        return $false
    } finally {
        $ErrorActionPreference = $previous
    }
}

# Prefer the `py` launcher first (the real interpreter on this host; it may
# legitimately live under WindowsApps and is validated by execution), then
# `python.exe` with the strict WindowsApps-stub rejection.
$candidate = $null
foreach ($name in 'py.exe', 'python.exe') {
    $cmd = Get-Command $name -ErrorAction SilentlyContinue
    if (-not $cmd) { continue }
    $allow = ($name -eq 'py.exe')
    if (Test-UsablePython -Candidate $cmd.Source -AllowWindowsApps:$allow) { $candidate = $cmd.Source; break }
}
if ($candidate) {
    Write-Output $candidate
    exit 0
}

if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) {
    New-Item -ItemType Directory -Force -Path $directory | Out-Null
    $archive = Join-Path $tooling $archiveName
    if (-not (Test-Path -LiteralPath $archive -PathType Leaf)) {
        $url = "https://www.python.org/ftp/python/$version/$archiveName"
        Invoke-WebRequest -Uri $url -OutFile $archive
    }
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $archive).Hash.ToLowerInvariant()
    if ($actual -cne $expectedSha256) {
        throw "Python archive checksum mismatch: expected=$expectedSha256 actual=$actual"
    }
    Expand-Archive -LiteralPath $archive -DestinationPath $directory -Force
}

if (-not (Test-UsablePython $executable)) {
    throw "Python executable missing or unusable after extraction: $executable"
}

Write-Output $executable

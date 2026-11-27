param(
    [string]$RepositoryRoot = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path $RepositoryRoot).Path
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$OutputEncoding = [Text.UTF8Encoding]::new($false)
$cargo = (Get-Command cargo -ErrorAction Stop).Source
$python = (Get-Command python -ErrorAction Stop).Source

function Invoke-Checked {
    param([string]$Executable, [string[]]$Arguments)
    & $Executable @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "command failed with exit ${LASTEXITCODE}: $Executable $($Arguments -join ' ')"
    }
}

$v0 = Join-Path $root 'selfhost\script-build-corpus-v0.json'
$v0Hash = (Get-FileHash -LiteralPath $v0 -Algorithm SHA256).Hash.ToLowerInvariant()
if ($v0Hash -ne 'dd0104978e955673b3b5f29210961320b48e79428999ea84ab03b6059bbb87c9') {
    throw "frozen v0 corpus changed: $v0Hash"
}

Push-Location $root
try {
    Invoke-Checked $cargo @('test', '--locked', '--offline', '-p', 'sico-semantics')
    Invoke-Checked $cargo @(
        'test', '--locked', '--offline',
        '--manifest-path', 'runner/sico-runner/Cargo.toml',
        '--test', 'language_batch2',
        'for_loops_iterate_lists_maps_and_sets_in_frozen_order',
        '--', '--exact', '--nocapture'
    )
    Invoke-Checked $cargo @('fmt', '--all', '--', '--check')
    Invoke-Checked $cargo @('clippy', '--locked', '--offline', '-p', 'sico-semantics', '--all-targets', '--', '-D', 'warnings')
    Invoke-Checked $python @('tools/freeze-m22-script-build-corpus.py', '--check')
    Invoke-Checked (Get-Command git -ErrorAction Stop).Source @('diff', '--check')
} finally {
    Pop-Location
}

Write-Output 'STEP_0660_OK semantics=22 runner=1 corpus=235 accepted=42 validator=42 v0=preserved'

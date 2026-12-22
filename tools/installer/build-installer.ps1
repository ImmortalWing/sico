[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$SourceRoot
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$resolvedSource = [IO.Path]::GetFullPath($SourceRoot).TrimEnd('\')
if (-not (Test-Path -LiteralPath $resolvedSource -PathType Container)) {
    throw "SourceRoot does not exist: $resolvedSource"
}

$iscc = Get-Command iscc -ErrorAction SilentlyContinue
if (-not $iscc) {
    $candidates = @(
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
        (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
    )
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            $iscc = [pscustomobject]@{ Source = $candidate }
            break
        }
    }
}

if (-not $iscc) {
    throw 'Inno Setup (ISCC.exe) is not installed on this machine. Install Inno Setup 6 and re-run this script.'
}

$issPath = Join-Path $PSScriptRoot 'sico.iss'
& $iscc.Source "/DSourceRoot=$resolvedSource" $issPath
if ($LASTEXITCODE -ne 0) {
    throw "ISCC.exe failed with exit code $LASTEXITCODE"
}
Write-Host 'SICO_INSTALLER_BUILD_OK'

[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$ManifestPath
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$path = Resolve-Path -LiteralPath $ManifestPath -ErrorAction Stop
$manifest = Get-Content -Raw -LiteralPath $path | ConvertFrom-Json
if ($manifest.schema -cne 'sico.toolchain-release.v1') { throw 'RELEASE_MANIFEST_SCHEMA_INVALID' }
if ($manifest.version -notmatch '^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$') { throw 'RELEASE_VERSION_INVALID' }
if ($manifest.commit -notmatch '^[0-9a-f]{40}$') { throw 'RELEASE_COMMIT_INVALID' }
if ($manifest.target -cne 'x86_64-pc-windows-gnu') { throw 'RELEASE_TARGET_INVALID' }
if (-not $manifest.toolchain -or -not $manifest.toolchain.rustc -or -not $manifest.toolchain.cargo) {
    throw 'TOOLCHAIN_IDENTITY_MISSING'
}
# The toolchain identity must name the GNU target the artifacts were built for.
# A manifest that claims a different host (e.g. MSVC) while the target says GNU
# is an inconsistency, not a separate evidence track: MSVC evidence must be
# named separately per strategy-review-replan-v1 section 9. Property access is
# via PSObject.Properties because Set-StrictMode makes a bare access on a
# missing property throw PropertyNotFoundException instead of evaluating to
# $null.
$tcNameProp = $manifest.toolchain.PSObject.Properties['name']
if ($null -eq $tcNameProp -or [string]::IsNullOrWhiteSpace([string]$tcNameProp.Value) -or
    [string]$tcNameProp.Value -notmatch 'x86_64-pc-windows-gnu$') {
    throw 'TOOLCHAIN_IDENTITY_INVALID'
}
$required = @('core', 'runner', 'ui', 'docs', 'match')
$entries = @($manifest.verification)
foreach ($scope in $required) {
    $matches = @($entries | Where-Object { $_.scope -ceq $scope })
    if ($matches.Count -eq 0) { throw "VERIFICATION_SCOPE_MISSING scope=$scope" }
    if ($matches.Count -ne 1) { throw "VERIFICATION_SCOPE_DUPLICATE scope=$scope" }
    $entry = $matches[0]
    if ($entry.exitCode -ne 0) { throw "VERIFICATION_SCOPE_FAILED scope=$scope exit=$($entry.exitCode)" }
    if (-not $entry.logPath) { throw "VERIFICATION_LOG_MISSING scope=$scope" }
    if ($entry.logSha256 -notmatch '^[0-9a-f]{64}$') { throw "VERIFICATION_LOG_DIGEST_INVALID scope=$scope" }
    # Every scope must record the GNU host it actually ran under. This is the
    # target-consistency belt: a scope that built MSVC while the manifest claims
    # GNU is rejected here instead of shipping an artifact/target mismatch.
    $hostProp = $entry.PSObject.Properties['toolchainHost']
    if ($null -eq $hostProp -or [string]::IsNullOrWhiteSpace([string]$hostProp.Value)) {
        throw "VERIFICATION_TOOLCHAIN_HOST_MISSING scope=$scope"
    }
    if ([string]$hostProp.Value -cne 'x86_64-pc-windows-gnu') {
        throw "VERIFICATION_TOOLCHAIN_MISMATCH scope=$scope host=$($hostProp.Value)"
    }
}
$unknown = @($entries | Where-Object { $_.scope -cnotin $required })
if ($unknown.Count -gt 0) { throw "VERIFICATION_SCOPE_UNKNOWN scope=$($unknown[0].scope)" }
Write-Output "RELEASE_MANIFEST_OK version=$($manifest.version) scopes=5 publishable=$($manifest.publishable.ToString().ToLowerInvariant())"

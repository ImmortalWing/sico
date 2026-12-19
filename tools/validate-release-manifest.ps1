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
}
$unknown = @($entries | Where-Object { $_.scope -cnotin $required })
if ($unknown.Count -gt 0) { throw "VERIFICATION_SCOPE_UNKNOWN scope=$($unknown[0].scope)" }
Write-Output "RELEASE_MANIFEST_OK version=$($manifest.version) scopes=5 publishable=$($manifest.publishable.ToString().ToLowerInvariant())"

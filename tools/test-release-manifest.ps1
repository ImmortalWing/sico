[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Resolve-Path (Join-Path $PSScriptRoot '..')
$validator = Join-Path $PSScriptRoot 'validate-release-manifest.ps1'
$testRoot = Join-Path $root 'target\tmp\release-manifest-test'
New-Item -ItemType Directory -Force -Path $testRoot | Out-Null

function Invoke-Validator {
    param([string]$ManifestPath)
    $ErrorActionPreference = 'Continue'
    $out = @(& powershell -NoProfile -ExecutionPolicy Bypass -File $validator -ManifestPath $ManifestPath 2>&1)
    $exit = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    return [pscustomobject]@{ Exit = $exit; Text = ($out -join "`n") }
}

function Assert-Rejected {
    param([string]$Label, [string]$ManifestPath, [string]$Expect)
    $res = Invoke-Validator -ManifestPath $ManifestPath
    if ($res.Exit -eq 0 -or $res.Text -notmatch [regex]::Escape($Expect)) {
        throw "$Label did not fail closed with '$Expect': $($res.Text)"
    }
}

function Write-Manifest {
    param([string]$Path, $Manifest)
    [IO.File]::WriteAllText($Path, ($Manifest | ConvertTo-Json -Depth 12), [Text.Encoding]::UTF8)
}

$manifest = [ordered]@{
    schema = 'sico.toolchain-release.v1'
    version = '0.1.0'
    commit = 'a41987233629f2145323d0d3cf5e2402b7d13691'
    target = 'x86_64-pc-windows-gnu'
    publishable = $false
    toolchain = [ordered]@{
        name = '1.100.0-x86_64-pc-windows-gnu'
        rustc = 'rustc 1.100.0'
        cargo = 'cargo 1.100.0'
    }
    verification = @()
}
foreach ($scope in 'core', 'runner', 'ui', 'docs', 'match') {
    $manifest.verification += [ordered]@{
        scope = $scope
        exitCode = 0
        logPath = "target/verify-logs/$scope.log"
        logSha256 = 'a' * 64
        toolchainHost = 'x86_64-pc-windows-gnu'
    }
}

# 1. Positive: a valid GNU manifest (every scope under the GNU host) is accepted.
$valid = Join-Path $testRoot 'valid.json'
Write-Manifest -Path $valid -Manifest $manifest
$okRes = Invoke-Validator -ManifestPath $valid
if ($okRes.Exit -ne 0 -or $okRes.Text -notmatch 'RELEASE_MANIFEST_OK') {
    throw "valid GNU manifest was rejected: $($okRes.Text)"
}

# 2. Revert-red: a scope that recorded the MSVC rustc host must be rejected.
#    This is the regression that fails on the OLD validator, which accepted any
#    host: it encodes "no phase may build MSVC while the manifest claims GNU"
#    (M81 evidence: verify.ps1 core stripped RUSTUP_TOOLCHAIN, so the gate built
#    MSVC while the manifest claimed GNU).
$msvc = ($manifest | ConvertTo-Json -Depth 12 | ConvertFrom-Json)
$msvc.verification = @($msvc.verification | ForEach-Object {
    if ($_.scope -ceq 'core') { $_.toolchainHost = 'x86_64-pc-windows-msvc' }
    $_
})
$msvcPath = Join-Path $testRoot 'msvc-host.json'
Write-Manifest -Path $msvcPath -Manifest $msvc
Assert-Rejected -Label 'msvc-host' -ManifestPath $msvcPath -Expect 'VERIFICATION_TOOLCHAIN_MISMATCH scope=core host=x86_64-pc-windows-msvc'

# 3. Revert-red: a scope that records no host at all must be rejected.
$nohost = ($manifest | ConvertTo-Json -Depth 12 | ConvertFrom-Json)
$nohost.verification = @($nohost.verification | ForEach-Object {
    if ($_.scope -ceq 'core') { $_.PSObject.Properties.Remove('toolchainHost') }
    $_
})
$nohostPath = Join-Path $testRoot 'no-host.json'
Write-Manifest -Path $nohostPath -Manifest $nohost
Assert-Rejected -Label 'no-host' -ManifestPath $nohostPath -Expect 'VERIFICATION_TOOLCHAIN_HOST_MISSING scope=core'

# 4. Revert-red: a toolchain identity that does not name the GNU target must be
#    rejected (the manifest must never claim a target the artifacts were not
#    built for).
$badtc = ($manifest | ConvertTo-Json -Depth 12 | ConvertFrom-Json)
$badtc.toolchain.name = '1.100.0-x86_64-pc-windows-msvc'
$badtcPath = Join-Path $testRoot 'bad-toolchain-name.json'
Write-Manifest -Path $badtcPath -Manifest $badtc
Assert-Rejected -Label 'bad-toolchain-name' -ManifestPath $badtcPath -Expect 'TOOLCHAIN_IDENTITY_INVALID'

# 5. Revert-red (existing): a missing runner scope must still fail closed.
$invalid = ($manifest | ConvertTo-Json -Depth 12 | ConvertFrom-Json)
$invalid.verification = @($manifest.verification | Where-Object { $_.scope -ne 'runner' })
$invalidPath = Join-Path $testRoot 'missing-runner.json'
Write-Manifest -Path $invalidPath -Manifest $invalid
Assert-Rejected -Label 'missing-runner' -ManifestPath $invalidPath -Expect 'VERIFICATION_SCOPE_MISSING scope=runner'

# 6. Source-contract regression: release-windows.ps1 must forward the resolved
#    toolchain to every verify scope, carry the typed GNU C preflight and the
#    cold-tree runner guard, and assert the per-scope host. A future edit that
#    silently drops the forwarding (the M81 MSVC/GNU inconsistency) fails here,
#    before it can reach the gate.
$releaseScript = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'release-windows.ps1')
$releaseTokens = @(
    'Invoke-VerificationScope -Scope $scope -Toolchain $gateToolchain',
    'VERIFICATION_TOOLCHAIN_MISMATCH',
    'PREFLIGHT_GNU_C_MISSING',
    'PREFLIGHT_GNU_C_BROKEN',
    'PREFLIGHT_SICO_RUNNER_MISSING'
)
foreach ($token in $releaseTokens) {
    if ($releaseScript -notmatch [regex]::Escape($token)) {
        throw "release-windows.ps1 regression: '$token' not present"
    }
}

Write-Output 'RELEASE_MANIFEST_TESTS_OK valid=1 revert_red=missing-runner,msvc-host,no-host,bad-toolchain-name source_contract=release-windows'

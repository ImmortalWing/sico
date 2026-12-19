[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Resolve-Path (Join-Path $PSScriptRoot '..')
$validator = Join-Path $PSScriptRoot 'validate-release-manifest.ps1'
$testRoot = Join-Path $root 'target\tmp\release-manifest-test'
New-Item -ItemType Directory -Force -Path $testRoot | Out-Null
$manifest = [ordered]@{
    schema = 'sico.toolchain-release.v1'
    version = '0.1.0'
    commit = 'a41987233629f2145323d0d3cf5e2402b7d13691'
    target = 'x86_64-pc-windows-gnu'
    publishable = $false
    toolchain = [ordered]@{ rustc = 'rustc 1.100.0'; cargo = 'cargo 1.100.0' }
    verification = @()
}
foreach ($scope in 'core', 'runner', 'ui', 'docs', 'match') {
    $manifest.verification += [ordered]@{
        scope = $scope
        exitCode = 0
        logPath = "target/verify-logs/$scope.log"
        logSha256 = 'a' * 64
    }
}
$valid = Join-Path $testRoot 'valid.json'
[IO.File]::WriteAllText($valid, ($manifest | ConvertTo-Json -Depth 8))
& $validator -ManifestPath $valid
$invalid = ($manifest | ConvertTo-Json -Depth 8 | ConvertFrom-Json)
$invalid.verification = @($manifest.verification | Where-Object { $_.scope -ne 'runner' })
$invalidPath = Join-Path $testRoot 'missing-runner.json'
[IO.File]::WriteAllText($invalidPath, ($invalid | ConvertTo-Json -Depth 8))
$ErrorActionPreference = 'Continue'
$red = @(& powershell -NoProfile -ExecutionPolicy Bypass -File $validator -ManifestPath $invalidPath 2>&1)
$redExit = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
if ($redExit -eq 0 -or ($red -join "`n") -notmatch 'VERIFICATION_SCOPE_MISSING scope=runner') {
    throw "missing-runner manifest did not fail closed: $($red -join "`n")"
}
Write-Output 'RELEASE_MANIFEST_TESTS_OK valid=1 revert_red=missing-runner'

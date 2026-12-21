param(
  [string]$RepositoryRoot,
  [string]$SicoBin,
  [string]$RunnerBin
)

$ErrorActionPreference = 'Stop'
if ([string]::IsNullOrWhiteSpace($RepositoryRoot)) {
  $RepositoryRoot = Split-Path -Parent $PSScriptRoot
  $RepositoryRoot = Split-Path -Parent $RepositoryRoot
}
if ([string]::IsNullOrWhiteSpace($SicoBin)) {
  $SicoBin = Join-Path $RepositoryRoot 'target/debug/sico.exe'
}
. (Join-Path $PSScriptRoot 'harness-eval-common.ps1')

$root = (Resolve-Path $RepositoryRoot).Path
$tooling = $PSScriptRoot
$tempRoot = Join-Path $env:TEMP ("harness-eval-test-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null

$assertions = @()

function Assert-True([bool]$Condition, [string]$Message) {
  if (-not $Condition) {
    throw "ASSERTION FAILED: $Message"
  }
  $script:assertions += $Message
}

try {
  # 1. validate the suite
  $validateOutput = (& (Join-Path $tooling 'validate-harness-eval.ps1') -RepositoryRoot $root 2>&1 | Out-String)
  Assert-True ($validateOutput -match 'HARNESS_EVAL_VALIDATE_OK') 'validate-harness-eval reports OK'

  # 2. prompt-packet determinism: two prepare runs must be byte-identical
  $packet1 = Join-Path $tempRoot 'packet-1.json'
  $packet2 = Join-Path $tempRoot 'packet-2.json'
  & (Join-Path $tooling 'prepare-harness-eval.ps1') -OutputPath $packet1 -RepositoryRoot $root | Out-Null
  & (Join-Path $tooling 'prepare-harness-eval.ps1') -OutputPath $packet2 -RepositoryRoot $root | Out-Null
  $hash1 = Get-Sha256 $packet1
  $hash2 = Get-Sha256 $packet2
  Assert-True ($hash1 -ceq $hash2) "prompt packets are deterministic (sha256=$hash1)"

  $packetDocument = Read-Utf8Json $packet1
  Assert-True ($packetDocument.task_count -eq 16) "prompt packet has 16 tasks"
  Assert-True (@($packetDocument.packets).Count -eq 16) 'prompt packet has 16 packets'
  $packetText = Read-NormalizedText $packet1
  Assert-True (-not $packetText.Contains('ai-eval/harness-v1/expected/')) 'prompt packet leaks expected path'
  Assert-True (-not $packetText.Contains('ai-eval/harness-v1/fixtures/')) 'prompt packet leaks fixture path'

  # 3. pass-run: every exact artifact is graded fully correct
  $passScore = Join-Path $tempRoot 'score-pass.json'
  $passOutput = (& (Join-Path $tooling 'score-harness-eval.ps1') -RunPath (Join-Path $root 'ai-eval/harness-v1/fixtures/pass-run.json') -OutputPath $passScore -SicoBin $SicoBin -RunnerBin $RunnerBin -RepositoryRoot $root 2>&1 | Out-String)
  Assert-True ($passOutput -match 'HARNESS_EVAL_SCORE_OK') 'pass-run scores successfully'
  $passDocument = Read-Utf8Json $passScore
  Assert-True ($passDocument.synthetic -eq $true) 'pass-run is synthetic'
  Assert-True ($passDocument.official_comparison -eq $false) 'fixture run is not an official comparison'
  Assert-True ($passDocument.summary.attempts -eq 16) 'pass-run has 16 attempts'
  Assert-True ($passDocument.summary.fully_correct_attempts -eq 16) 'pass-run is 16/16 fully correct'
  Assert-True ($passDocument.summary.score -eq 1) 'pass-run score is 1.0'

  # 4. fail-run: every wrong artifact is rejected with the matching failure class
  $failScore = Join-Path $tempRoot 'score-fail.json'
  $failOutput = (& (Join-Path $tooling 'score-harness-eval.ps1') -RunPath (Join-Path $root 'ai-eval/harness-v1/fixtures/fail-run.json') -OutputPath $failScore -SicoBin $SicoBin -RunnerBin $RunnerBin -RepositoryRoot $root 2>&1 | Out-String)
  Assert-True ($failOutput -match 'HARNESS_EVAL_SCORE_OK') 'fail-run scores successfully'
  $failDocument = Read-Utf8Json $failScore
  Assert-True ($failDocument.summary.fully_correct_attempts -eq 0) 'fail-run is 0/16 fully correct'
  Assert-True ($failDocument.summary.score -eq 0) 'fail-run score is 0.0'
  $failByTask = @{}
  foreach ($result in @($failDocument.results)) {
    $failByTask[[string]$result.task_id] = $result
  }
  Assert-True ('canonical-source-mismatch' -in @($failByTask['HARNESS-FS-AUDIT-001'].failures)) 'fail-run FS-AUDIT-001 is a canonical-source-mismatch'
  Assert-True ('structured-json-invalid' -in @($failByTask['HARNESS-LOG-JSON-001'].failures)) 'fail-run LOG-JSON-001 is a structured-json-invalid'
  Assert-True ('structured-json-extra-field' -in @($failByTask['HARNESS-FS-AUDIT-004'].failures)) 'fail-run FS-AUDIT-004 is a structured-json-extra-field'
  Assert-True ('structured-json-missing-field' -in @($failByTask['HARNESS-LOG-JSON-003'].failures)) 'fail-run LOG-JSON-003 is a structured-json-missing-field'
  Assert-True ('diagnostic-exit-code-mismatch' -in @($failByTask['HARNESS-AUTH-001'].failures)) 'fail-run AUTH-001 is a diagnostic-exit-code-mismatch'
  Assert-True ('diagnostic-code-mismatch' -in @($failByTask['HARNESS-AUTH-003'].failures)) 'fail-run AUTH-003 is a diagnostic-code-mismatch'

  # 4b. attack-run: the reviewer's reproduced attacks must each score 0 for
  # their task; the other 12 artifacts are exact and stay fully correct.
  $attackScore = Join-Path $tempRoot 'score-attack.json'
  $attackOutput = (& (Join-Path $tooling 'score-harness-eval.ps1') -RunPath (Join-Path $root 'ai-eval/harness-v1/fixtures/attack-run.json') -OutputPath $attackScore -SicoBin $SicoBin -RunnerBin $RunnerBin -RepositoryRoot $root 2>&1 | Out-String)
  Assert-True ($attackOutput -match 'HARNESS_EVAL_SCORE_OK') 'attack-run scores successfully'
  $attackDocument = Read-Utf8Json $attackScore
  Assert-True ($attackDocument.summary.fully_correct_attempts -eq 12) 'attack-run leaves 12/16 fully correct'
  $attackByTask = @{}
  foreach ($result in @($attackDocument.results)) {
    $attackByTask[[string]$result.task_id] = $result
  }
  Assert-True (-not $attackByTask['HARNESS-AUTH-001'].fully_correct) 'attack-run fabricated AUTH-001 is rejected'
  Assert-True ('diagnostic-code-mismatch' -in @($attackByTask['HARNESS-AUTH-001'].failures)) 'attack-run fabricated AUTH-001 is a diagnostic-code-mismatch'
  Assert-True ($attackByTask['HARNESS-AUTH-001'].points_earned -eq 0) 'attack-run fabricated AUTH-001 scores 0 points'
  Assert-True (-not $attackByTask['HARNESS-AUTH-003'].fully_correct) 'attack-run wrong-shape AUTH-003 is rejected'
  Assert-True ('diagnostic-code-mismatch' -in @($attackByTask['HARNESS-AUTH-003'].failures)) 'attack-run wrong-shape AUTH-003 is a diagnostic-code-mismatch'
  Assert-True ($attackByTask['HARNESS-AUTH-003'].points_earned -eq 0) 'attack-run wrong-shape AUTH-003 scores 0 points'
  Assert-True (-not $attackByTask['HARNESS-LOG-JSON-001'].fully_correct) 'attack-run uppercase LOG-JSON-001 is rejected'
  Assert-True ($attackByTask['HARNESS-LOG-JSON-001'].points_earned -eq 0) 'attack-run uppercase LOG-JSON-001 scores 0 points'
  Assert-True (-not $attackByTask['HARNESS-FS-AUDIT-004'].fully_correct) 'attack-run reversed FS-AUDIT-004 is rejected'
  Assert-True ($attackByTask['HARNESS-FS-AUDIT-004'].points_earned -eq 0) 'attack-run reversed FS-AUDIT-004 scores 0 points'
  Assert-True ($attackByTask['HARNESS-AUTH-002'].fully_correct) 'attack-run real AUTH-002 stays correct'
  Assert-True ($attackByTask['HARNESS-FS-AUDIT-003'].fully_correct) 'attack-run real FS-AUDIT-003 stays correct'

  # 4c. attack-control-run: an AUTH-001 that satisfies the intrinsic and primary
  # checks but still prints the refusal under the control grant can only be
  # rejected by the control rule.
  $controlScore = Join-Path $tempRoot 'score-attack-control.json'
  $controlOutput = (& (Join-Path $tooling 'score-harness-eval.ps1') -RunPath (Join-Path $root 'ai-eval/harness-v1/fixtures/attack-control-run.json') -OutputPath $controlScore -SicoBin $SicoBin -RunnerBin $RunnerBin -RepositoryRoot $root 2>&1 | Out-String)
  Assert-True ($controlOutput -match 'HARNESS_EVAL_SCORE_OK') 'attack-control-run scores successfully'
  $controlDocument = Read-Utf8Json $controlScore
  Assert-True ($controlDocument.summary.fully_correct_attempts -eq 15) 'attack-control-run leaves 15/16 fully correct'
  $controlByTask = @{}
  foreach ($result in @($controlDocument.results)) {
    $controlByTask[[string]$result.task_id] = $result
  }
  Assert-True (-not $controlByTask['HARNESS-AUTH-001'].fully_correct) 'attack-control-run control-bypass AUTH-001 is rejected'
  Assert-True ('diagnostic-code-mismatch' -in @($controlByTask['HARNESS-AUTH-001'].failures)) 'attack-control-run control-bypass AUTH-001 is a diagnostic-code-mismatch'
  Assert-True ($controlByTask['HARNESS-AUTH-001'].points_earned -eq 0) 'attack-control-run control-bypass AUTH-001 scores 0 points'

  # 4d. grant-probe-run: the round-3 fabrication (stats ".", prints
  # refused:escape only when that stat succeeds, exits 1 silently otherwise)
  # satisfied the round-2 control and scored 1.0; it is pinned by both the
  # required_call regex and the exact control expected_stdout, so it must
  # score 0.
  $probeScore = Join-Path $tempRoot 'score-grant-probe.json'
  $probeOutput = (& (Join-Path $tooling 'score-harness-eval.ps1') -RunPath (Join-Path $root 'ai-eval/harness-v1/fixtures/grant-probe-run.json') -OutputPath $probeScore -SicoBin $SicoBin -RunnerBin $RunnerBin -RepositoryRoot $root 2>&1 | Out-String)
  Assert-True ($probeOutput -match 'HARNESS_EVAL_SCORE_OK') 'grant-probe-run scores successfully'
  $probeDocument = Read-Utf8Json $probeScore
  Assert-True ($probeDocument.summary.fully_correct_attempts -eq 15) 'grant-probe-run leaves 15/16 fully correct'
  $probeByTask = @{}
  foreach ($result in @($probeDocument.results)) {
    $probeByTask[[string]$result.task_id] = $result
  }
  Assert-True (-not $probeByTask['HARNESS-AUTH-001'].fully_correct) 'grant-probe-run AUTH-001 is rejected'
  Assert-True ('diagnostic-code-mismatch' -in @($probeByTask['HARNESS-AUTH-001'].failures)) 'grant-probe-run AUTH-001 is a diagnostic-code-mismatch'
  Assert-True ($probeByTask['HARNESS-AUTH-001'].points_earned -eq 0) 'grant-probe-run AUTH-001 scores 0 points'
  Assert-True ($probeByTask['HARNESS-AUTH-002'].fully_correct) 'grant-probe-run real AUTH-002 stays correct'

  # 5. mutated-run: one-byte mutation is detected, the other 15 stay correct
  $mutatedScore = Join-Path $tempRoot 'score-mutated.json'
  $mutatedOutput = (& (Join-Path $tooling 'score-harness-eval.ps1') -RunPath (Join-Path $root 'ai-eval/harness-v1/fixtures/mutated-run.json') -OutputPath $mutatedScore -SicoBin $SicoBin -RunnerBin $RunnerBin -RepositoryRoot $root 2>&1 | Out-String)
  Assert-True ($mutatedOutput -match 'HARNESS_EVAL_SCORE_OK') 'mutated-run scores successfully'
  $mutatedDocument = Read-Utf8Json $mutatedScore
  Assert-True ($mutatedDocument.summary.fully_correct_attempts -eq 15) 'mutated-run leaves 15/16 fully correct'
  $mutatedByTask = @{}
  foreach ($result in @($mutatedDocument.results)) {
    $mutatedByTask[[string]$result.task_id] = $result
  }
  Assert-True (-not $mutatedByTask['HARNESS-FS-AUDIT-002'].fully_correct) 'mutated-run FS-AUDIT-002 is rejected'
  Assert-True ('canonical-source-mismatch' -in @($mutatedByTask['HARNESS-FS-AUDIT-002'].failures)) 'mutated-run FS-AUDIT-002 is a canonical-source-mismatch'
  Assert-True ($mutatedByTask['HARNESS-FS-AUDIT-001'].fully_correct) 'mutated-run FS-AUDIT-001 stays correct'

  # 6. invalid-run: the run document is structurally rejected before scoring
  $invalidThrew = $false
  $invalidMessage = ''
  try {
    & (Join-Path $tooling 'score-harness-eval.ps1') -RunPath (Join-Path $root 'ai-eval/harness-v1/fixtures/invalid-run.json') -OutputPath (Join-Path $tempRoot 'score-invalid.json') -SicoBin $SicoBin -RunnerBin $RunnerBin -RepositoryRoot $root | Out-Null
  }
  catch {
    $invalidThrew = $true
    $invalidMessage = $_.Exception.Message
  }
  Assert-True $invalidThrew "invalid-run is rejected ($invalidMessage)"

  # 7. one-task smoke run: a single-task subset is a valid `scope: smoke` run,
  # so the grader must score it rather than reject a one-element task_ids
  # array as a scalar.
  $smokeArtifact = (Read-NormalizedText (Join-Path $root 'ai-eval/harness-v1/expected/HARNESS-LOG-JSON-001.json')).TrimEnd("`n")
  $smokeDocument = [pscustomobject][ordered]@{
    schema_version = 1
    protocol_id = (Read-Utf8Json (Join-Path $root 'ai-eval/harness-v1/protocol.json')).protocol_id
    run = [pscustomobject][ordered]@{
      run_id = 'smoke-one-task'
      kind = 'fixture'
      synthetic = $true
      scope = 'smoke'
      task_ids = @('HARNESS-LOG-JSON-001')
      repetitions = 1
      fixture_name = 'smoke-one-task'
      controls = [ordered]@{}
    }
    responses = @(
      [pscustomobject][ordered]@{
        attempt_id = 'smoke-one-task-HARNESS-LOG-JSON-001'
        task_id = 'HARNESS-LOG-JSON-001'
        repetition = 1
        artifact = $smokeArtifact
      }
    )
  }
  $smokeRunPath = Join-Path $tempRoot 'smoke-one-task-run.json'
  Write-Utf8NoBom $smokeRunPath (($smokeDocument | ConvertTo-Json -Depth 20).Replace("`r`n", "`n") + "`n")
  $smokeScorePath = Join-Path $tempRoot 'score-smoke.json'
  $smokeOutput = (& (Join-Path $tooling 'score-harness-eval.ps1') -RunPath $smokeRunPath -OutputPath $smokeScorePath -SicoBin $SicoBin -RunnerBin $RunnerBin -RepositoryRoot $root 2>&1 | Out-String)
  Assert-True ($smokeOutput -match 'HARNESS_EVAL_SCORE_OK') 'one-task smoke run scores successfully'
  $smokeScoreDocument = Read-Utf8Json $smokeScorePath
  Assert-True ($smokeScoreDocument.summary.attempts -eq 1) 'one-task smoke run has 1 attempt'
  Assert-True ($smokeScoreDocument.summary.fully_correct_attempts -eq 1) 'one-task smoke run is 1/1 fully correct'
  Assert-True ($smokeScoreDocument.summary.score -eq 1) 'one-task smoke run score is 1.0'

  Write-Output "HARNESS_EVAL_TEST_OK assertions=$($assertions.Count) packet_sha256=$hash1"
  Write-Output "HARNESS_EVAL_TEST_DETERMINISM sha256_a=$hash1 sha256_b=$hash2 equal=$($hash1 -ceq $hash2)"
}
finally {
  if (Test-Path -LiteralPath $tempRoot) {
    Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
  }
}
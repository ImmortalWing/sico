param(
  [string]$RepositoryRoot
)

$ErrorActionPreference = 'Stop'
if ([string]::IsNullOrWhiteSpace($RepositoryRoot)) {
  $RepositoryRoot = Split-Path -Parent $PSScriptRoot
  $RepositoryRoot = Split-Path -Parent $RepositoryRoot
}
. (Join-Path $PSScriptRoot 'harness-eval-common.ps1')

$root = (Resolve-Path $RepositoryRoot).Path
$protocol = Read-Utf8Json (Join-Path $root 'ai-eval/harness-v1/protocol.json')
$tasks = @(Get-HarnessTasks $root)
$allTaskIds = @($tasks.task_id)
$taskById = @{}
foreach ($task in $tasks) {
  $taskById[$task.task_id] = $task
}

function Expected-Artifact([object]$Task) {
  return (Read-NormalizedText (Join-Path $root $Task.expected_path)).TrimEnd("`n")
}

function New-FixtureRun([string]$FixtureName, [hashtable]$Artifacts) {
  $responses = foreach ($taskId in $allTaskIds) {
    [pscustomobject][ordered]@{
      attempt_id = "$FixtureName-$taskId"
      task_id = $taskId
      repetition = 1
      artifact = $Artifacts[$taskId]
    }
  }
  return [pscustomobject][ordered]@{
    schema_version = 1
    protocol_id = [string]$protocol.protocol_id
    run = [pscustomobject][ordered]@{
      run_id = "$FixtureName"
      kind = 'fixture'
      synthetic = $true
      scope = 'full'
      task_ids = @($allTaskIds)
      repetitions = 1
      fixture_name = $FixtureName
    }
    responses = @($responses)
  }
}

function Replace-First([string]$Text, [string]$Old, [string]$New) {
  $index = $Text.IndexOf($Old, [StringComparison]::Ordinal)
  if ($index -lt 0) {
    throw "mutation target does not contain '$Old'"
  }
  return $Text.Substring(0, $index) + $New + $Text.Substring($index + $Old.Length)
}

function Write-Fixture([string]$FixtureName, [object]$Document) {
  $path = Join-Path $root "ai-eval/harness-v1/fixtures/$FixtureName.json"
  Write-Utf8NoBom $path ((($Document | ConvertTo-Json -Depth 20).Replace("`r`n", "`n")) + "`n")
  Write-Output "fixture written: $path sha256=$(Get-Sha256 $path)"
}

# pass-run: every artifact is the exact canonical expected artifact.
$passArtifacts = @{}
foreach ($taskId in $allTaskIds) {
  $passArtifacts[$taskId] = (Expected-Artifact $taskById[$taskId])
}
Write-Fixture 'pass-run' (New-FixtureRun 'pass-run' $passArtifacts)

# fail-run: every artifact is deliberately wrong, covering the failure classes.
$failArtifacts = @{}
$trivial = @'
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
  return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
'@.TrimEnd("`n")

$brokenSource = 'record ScriptInput:`n  field arguments: List[Text]`nend record`n'
foreach ($taskId in $allTaskIds) {
  $task = $taskById[$taskId]
  switch ($task.grading_rule) {
    'canonical-source-exact-v1' { $failArtifacts[$taskId] = $brokenSource }
    'expected-diagnostic-code-v1' { $failArtifacts[$taskId] = $trivial }
    'structured-json-match-v1' {
      if ($taskId -eq 'HARNESS-LOG-JSON-001') {
        $failArtifacts[$taskId] = 'this is not json'
      }
      elseif ($taskId -eq 'HARNESS-FS-AUDIT-004') {
        $failArtifacts[$taskId] = '{"root_entries":999,"file_entries":999,"extra":1}'
      }
      elseif ($taskId -eq 'HARNESS-LOG-JSON-003') {
        $failArtifacts[$taskId] = '{}'
      }
      else {
        $failArtifacts[$taskId] = '{"unexpected_field":0}'
      }
    }
    default { throw "task ${taskId}: unsupported grading rule $($task.grading_rule)" }
  }
}
Write-Fixture 'fail-run' (New-FixtureRun 'fail-run' $failArtifacts)

# mutated-run: one byte of one canonical source is mutated, everything else is correct.
$mutatedArtifacts = @{}
foreach ($taskId in $allTaskIds) {
  $mutatedArtifacts[$taskId] = (Expected-Artifact $taskById[$taskId])
}
$mutatedTaskId = 'HARNESS-FS-AUDIT-002'
$mutatedSource = Replace-First $mutatedArtifacts[$mutatedTaskId] 'walk' 'wall'
if ($mutatedSource -ceq $mutatedArtifacts[$mutatedTaskId]) {
  throw 'one-byte mutation did not change the artifact'
}
$mutatedArtifacts[$mutatedTaskId] = $mutatedSource
Write-Fixture 'mutated-run' (New-FixtureRun 'mutated-run' $mutatedArtifacts)

# invalid-run: structurally invalid (duplicate attempt_id, missing task/repetition key).
$invalidDocument = New-FixtureRun 'invalid-run' $passArtifacts
$invalidResponses = @($invalidDocument.responses)
$invalidResponses[0] = $invalidResponses[1]
$invalidDocument.responses = $invalidResponses
Write-Fixture 'invalid-run' $invalidDocument

Write-Output 'HARNESS_EVAL_FIXTURES_OK'
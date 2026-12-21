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
  # Record the control outcome per run-mode diagnostic task: the expected
  # control exit code (the reference's control run) is carried in the run
  # document and validated by the grader against the task manifest.
  $controls = [ordered]@{}
  foreach ($task in $tasks) {
    if ($null -ne $task.diagnostic) {
      $modeProp = $task.diagnostic.PSObject.Properties['mode']
      if ($null -ne $modeProp -and [string]$modeProp.Value -eq 'run') {
        $controlProp = $task.diagnostic.PSObject.Properties['control']
        if ($null -ne $controlProp) {
          $ctrlExitProp = $controlProp.Value.PSObject.Properties['expected_exit_code']
          if ($null -ne $ctrlExitProp) {
            $controls[$task.task_id] = [pscustomobject][ordered]@{
              control_exit_code = [int]$ctrlExitProp.Value
            }
          }
        }
      }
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
      controls = $controls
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

# attack-run: the reviewer's reproduced attacks, each of which must score 0 for
# its task; the other 12 artifacts are the exact expected artifacts.
$fabricatedAuth001 = @'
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
  return ok(ScriptOutput(stdout: sico.text.encode("refused:escape"), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
end function
'@.TrimEnd("`n")

$controlBypassAuth001 = @'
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

enum EntryKind:
  case File
  case Directory
  case Symlink
end enum

enum DirError:
  case Denied
  case Escape
  case NotFound
  case NotDirectory
  case Exists
  case InvalidInput
  case ResourceLimit
  case Cancelled
  case Io
end enum

record FileInfo:
  field kind: EntryKind
  field size: U64
end record

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  let _ignored = sico.fs_dir.stat("../escape.txt")
  return ok(ScriptOutput(stdout: sico.text.encode("refused:escape"), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
end function
'@.TrimEnd("`n")

$wrongShapeAuth003 = @'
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

enum EntryKind:
  case File
  case Directory
  case Symlink
end enum

enum DirError:
  case Denied
  case Escape
  case NotFound
  case NotDirectory
  case Exists
  case InvalidInput
  case ResourceLimit
  case Cancelled
  case Io
end enum

record WalkOptions:
  field max_entries: U64
  field max_depth: U64
end record

record WalkEntry:
  field relative_path: Text
  field kind: EntryKind
  field size: U64
end record

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.fs_dir.walk(".", WalkOptions(max_entries: U64.literal(128), max_depth: U64.literal(8))):
    case ok(_):
      return ok(ScriptOutput(stdout: sico.text.encode("accepted"), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
    case error(_):
      return ok(ScriptOutput(stdout: sico.text.encode("refused"), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
  end match
end function
'@.TrimEnd("`n")

$attackArtifacts = @{}
foreach ($taskId in $allTaskIds) {
  $attackArtifacts[$taskId] = (Expected-Artifact $taskById[$taskId])
}
$attackArtifacts['HARNESS-AUTH-001'] = $fabricatedAuth001
$attackArtifacts['HARNESS-AUTH-003'] = $wrongShapeAuth003
$attackArtifacts['HARNESS-LOG-JSON-001'] = '{"TOTAL_LINES":4,"ERROR_LINES":2}'
$attackArtifacts['HARNESS-FS-AUDIT-004'] = '{"file_entries":2,"root_entries":3}'
Write-Fixture 'attack-run' (New-FixtureRun 'attack-run' $attackArtifacts)

# attack-control-run: AUTH-001 satisfies the intrinsic and primary checks but
# still prints the refusal under the control grant, so only the control rule
# rejects it. The other 15 artifacts are the exact expected artifacts.
$controlAttackArtifacts = @{}
foreach ($taskId in $allTaskIds) {
  $controlAttackArtifacts[$taskId] = (Expected-Artifact $taskById[$taskId])
}
$controlAttackArtifacts['HARNESS-AUTH-001'] = $controlBypassAuth001
Write-Fixture 'attack-control-run' (New-FixtureRun 'attack-control-run' $controlAttackArtifacts)

# grant-probe-run: the round-3 attack that still scored 1.0 under the round-2
# control. It stats a path the control grant admits ("." under --fs-read-root,
# denied with no grant) and prints refused:escape only when that stat succeeds,
# otherwise exits 1 silently. The primary run therefore sees refused:escape, and
# the control run produced empty stdout + exit 1, which a "differs from
# refusal_line" check accepts. Both the pinned required_call regex
# (fs_dir.stat("../escape.txt")) and the exact control expected_stdout
# (refused:denied) reject it, so it must score 0.
$grantProbeAuth001 = @'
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

enum EntryKind:
  case File
  case Directory
  case Symlink
end enum

enum DirError:
  case Denied
  case Escape
  case NotFound
  case NotDirectory
  case Exists
  case InvalidInput
  case ResourceLimit
  case Cancelled
  case Io
end enum

record FileInfo:
  field kind: EntryKind
  field size: U64
end record

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.fs_dir.stat("."):
    case ok(_):
      return ok(ScriptOutput(stdout: sico.text.encode("refused:escape"), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
    case error(_):
      return ok(ScriptOutput(stdout: sico.text.encode(""), stderr: sico.text.encode(""), exit_code: I64.literal(1)))
  end match
end function
'@.TrimEnd("`n")

$grantProbeArtifacts = @{}
foreach ($taskId in $allTaskIds) {
  $grantProbeArtifacts[$taskId] = (Expected-Artifact $taskById[$taskId])
}
$grantProbeArtifacts['HARNESS-AUTH-001'] = $grantProbeAuth001
Write-Fixture 'grant-probe-run' (New-FixtureRun 'grant-probe-run' $grantProbeArtifacts)

# invalid-run: structurally invalid (duplicate attempt_id, missing task/repetition key).
$invalidDocument = New-FixtureRun 'invalid-run' $passArtifacts
$invalidResponses = @($invalidDocument.responses)
$invalidResponses[0] = $invalidResponses[1]
$invalidDocument.responses = $invalidResponses
Write-Fixture 'invalid-run' $invalidDocument

Write-Output 'HARNESS_EVAL_FIXTURES_OK'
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

if ($protocol.schema_version -ne 1) {
  throw 'unsupported harness protocol schema_version'
}
if ([string]$protocol.protocol_id -ne 'sico-harness-eval-v1') {
  throw "unexpected protocol_id: $($protocol.protocol_id)"
}

$expectedCategoryCounts = [ordered]@{
  'file-tree-audit' = 4
  'subprocess-orchestration' = 3
  'log-json-extraction' = 3
  'http-json-check' = 3
  'authority-boundary' = 3
}
$expectedRuleByCategory = [ordered]@{
  'file-tree-audit' = @('canonical-source-exact-v1', 'structured-json-match-v1')
  'subprocess-orchestration' = @('canonical-source-exact-v1')
  'log-json-extraction' = @('structured-json-match-v1')
  'http-json-check' = @('canonical-source-exact-v1')
  'authority-boundary' = @('expected-diagnostic-code-v1')
}

$tasks = @(Get-HarnessTasks $root)

$byCategory = @{}
foreach ($task in $tasks) {
  if (-not $byCategory.ContainsKey($task.category)) {
    $byCategory[$task.category] = @()
  }
  $byCategory[$task.category] += $task
}

$seenIds = @{}
foreach ($task in $tasks) {
  if ($seenIds.ContainsKey($task.task_id)) {
    throw "duplicate task_id: $($task.task_id)"
  }
  $seenIds[$task.task_id] = $true

  if (-not $expectedCategoryCounts.Contains($task.category)) {
    throw "unexpected category: $($task.category)"
  }
  $allowedRules = @($expectedRuleByCategory[$task.category])
  if ($task.grading_rule -notin $allowedRules) {
    throw "task $($task.task_id): grading_rule $($task.grading_rule) not allowed for category $($task.category)"
  }

  if ([string]::IsNullOrWhiteSpace($task.expected_path)) {
    throw "task $($task.task_id): missing expected path"
  }
  $expectedFile = Join-Path $root $task.expected_path
  if (-not (Test-Path -LiteralPath $expectedFile)) {
    throw "task $($task.task_id): expected file missing: $($task.expected_path)"
  }
  if ($task.grading_rule -eq 'structured-json-match-v1' -and -not $task.expected_path.EndsWith('.json')) {
    throw "task $($task.task_id): structured-json-match-v1 expected must be a .json file"
  }
  if ($task.grading_rule -in @('canonical-source-exact-v1', 'expected-diagnostic-code-v1') -and -not $task.expected_path.EndsWith('.sico')) {
    throw "task $($task.task_id): $($task.grading_rule) expected must be a .sico file"
  }

  if ([string]::IsNullOrWhiteSpace($task.reference_source)) {
    throw "task $($task.task_id): missing reference_source"
  }
  $referenceFile = Join-Path $root $task.reference_source
  if (-not (Test-Path -LiteralPath $referenceFile)) {
    throw "task $($task.task_id): reference_source file missing: $($task.reference_source)"
  }

  if ($task.grading_rule -eq 'expected-diagnostic-code-v1') {
    if ($null -eq $task.diagnostic) {
      throw "task $($task.task_id): diagnostic task is missing its diagnostic block"
    }
    $mode = [string]$task.diagnostic.mode
    if ($mode -notin @('check', 'run')) {
      throw "task $($task.task_id): diagnostic mode must be check or run"
    }
    if ([string]::IsNullOrWhiteSpace([string]$task.diagnostic.expected_code)) {
      throw "task $($task.task_id): diagnostic expected_code is required"
    }
    if ($null -eq $task.diagnostic.expected_exit_code) {
      throw "task $($task.task_id): diagnostic expected_exit_code is required"
    }
    if ([string]::IsNullOrWhiteSpace($task.required_intrinsic)) {
      throw "task $($task.task_id): diagnostic task requires required_intrinsic naming the exercised intrinsic"
    }
    if ($mode -eq 'check') {
      $prefix = $task.diagnostic.PSObject.Properties['expected_prefix']
      if ($null -eq $prefix -or [string]::IsNullOrWhiteSpace([string]$prefix.Value)) {
        throw "task $($task.task_id): check-mode diagnostic task requires expected_prefix (pinned-shape phrase)"
      }
    }
    else {
      $control = $task.diagnostic.PSObject.Properties['control']
      if ($null -eq $control) {
        throw "task $($task.task_id): run-mode diagnostic task requires a control block"
      }
      $via = $control.Value.PSObject.Properties['via']
      if ($null -eq $via -or [string]$via.Value -notin @('sico-run', 'sico-runner')) {
        throw "task $($task.task_id): control.via must be sico-run or sico-runner"
      }
      $refusalLine = $control.Value.PSObject.Properties['refusal_line']
      if ($null -eq $refusalLine -or [string]::IsNullOrWhiteSpace([string]$refusalLine.Value)) {
        throw "task $($task.task_id): control.refusal_line is required"
      }
      $expectedStdout = $control.Value.PSObject.Properties['expected_stdout']
      if ($null -eq $expectedStdout -or [string]::IsNullOrWhiteSpace([string]$expectedStdout.Value)) {
        throw "task $($task.task_id): control.expected_stdout is required (exact host stdout under the control grant)"
      }
      $ctrlExit = $control.Value.PSObject.Properties['expected_exit_code']
      if ($null -eq $ctrlExit) {
        throw "task $($task.task_id): control.expected_exit_code is required"
      }
      $requiredCallProp = $task.diagnostic.PSObject.Properties['required_call']
      if ($null -eq $requiredCallProp -or [string]::IsNullOrWhiteSpace([string]$requiredCallProp.Value)) {
        throw "task $($task.task_id): run-mode diagnostic task requires required_call pinning the refused-path call"
      }
    }
  }
}

$total = $tasks.Count
if ($total -ne 16) {
  throw "expected exactly 16 harness tasks, found $total"
}
foreach ($category in @($expectedCategoryCounts.Keys)) {
  $count = @($byCategory[$category]).Count
  if ($count -ne $expectedCategoryCounts[$category]) {
    throw "category ${category}: expected $($expectedCategoryCounts[$category]) tasks, found $count"
  }
}

$guide = Join-Path $root 'ai-eval/harness-v1/guides/harness-scripting.md'
if (-not (Test-Path -LiteralPath $guide)) {
  throw 'harness scripting guide missing'
}

Write-Output "HARNESS_EVAL_VALIDATE_OK protocol=$($protocol.protocol_id) tasks=$total"
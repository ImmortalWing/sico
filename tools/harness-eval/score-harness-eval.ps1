param(
  [Parameter(Mandatory = $true)]
  [string]$RunPath,
  [Parameter(Mandatory = $true)]
  [string]$OutputPath,
  [string]$PromptPacketPath,
  [string]$SicoBin,
  [string]$RunnerBin,
  [string]$RepositoryRoot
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

function Assert-String([object]$Value, [string]$Name) {
  if ($Value -isnot [string] -or [string]::IsNullOrWhiteSpace($Value)) {
    throw "$Name must be a non-empty string"
  }
}

function Assert-Boolean([object]$Value, [string]$Name) {
  if ($Value -isnot [bool]) {
    throw "$Name must be a JSON boolean"
  }
}

function Assert-Integer([object]$Value, [string]$Name, [int]$Minimum) {
  if ($Value -is [bool] -or $Value -isnot [ValueType] -or [double]$Value -ne [Math]::Truncate([double]$Value) -or [int64]$Value -lt $Minimum) {
    throw "$Name must be an integer greater than or equal to $Minimum"
  }
}

function Assert-NonNegativeNumber([object]$Value, [string]$Name) {
  if ($null -eq $Value -or $Value -is [bool] -or -not ($Value -is [ValueType]) -or [double]$Value -lt 0) {
    throw "$Name must be a non-negative number"
  }
}

function Quote-Argument([string]$Argument) {
  if ($Argument -match '^\S+$' -and -not $Argument.Contains('"')) {
    return $Argument
  }
  return '"' + $Argument.Replace('"', '\"') + '"'
}

function Run-Captured([string]$Exe, [string[]]$Arguments, [string]$WorkDir) {
  $stamp = [Guid]::NewGuid().ToString('N')
  $inFile = Join-Path $env:TEMP "harn-eval-in-$stamp.txt"
  $outFile = Join-Path $env:TEMP "harn-eval-out-$stamp.txt"
  $errFile = Join-Path $env:TEMP "harn-eval-err-$stamp.txt"
  [IO.File]::WriteAllBytes($inFile, [byte[]]@())
  $argumentText = (@($Arguments | ForEach-Object { Quote-Argument $_ }) -join ' ')
  try {
    $process = Start-Process -FilePath $Exe -ArgumentList $argumentText -WorkingDirectory $WorkDir `
      -NoNewWindow -Wait -PassThru `
      -RedirectStandardInput $inFile -RedirectStandardOutput $outFile -RedirectStandardError $errFile
    $exitCode = $process.ExitCode
    return [pscustomobject]@{
      ExitCode = $exitCode
      Stdout = if (Test-Path -LiteralPath $outFile) { (Read-NormalizedText $outFile) } else { '' }
      Stderr = if (Test-Path -LiteralPath $errFile) { (Read-NormalizedText $errFile) } else { '' }
    }
  }
  finally {
    if (Test-Path -LiteralPath $inFile) { Remove-Item -LiteralPath $inFile -Force -ErrorAction SilentlyContinue }
    if (Test-Path -LiteralPath $outFile) { Remove-Item -LiteralPath $outFile -Force -ErrorAction SilentlyContinue }
    if (Test-Path -LiteralPath $errFile) { Remove-Item -LiteralPath $errFile -Force -ErrorAction SilentlyContinue }
  }
}

$root = (Resolve-Path $RepositoryRoot).Path
$protocol = Read-Utf8Json (Join-Path $root 'ai-eval/harness-v1/protocol.json')
$allTasks = @(Get-HarnessTasks $root)
$taskById = @{}
foreach ($task in $allTasks) {
  $taskById[$task.task_id] = $task
}

$diagnosticNeeded = @($allTasks | Where-Object { $_.grading_rule -eq 'expected-diagnostic-code-v1' })
if ($diagnosticNeeded.Count -gt 0) {
  if (-not (Test-Path -LiteralPath $SicoBin)) {
    throw "SicoBin is required for diagnostic tasks but was not found: $SicoBin"
  }
  if ([string]::IsNullOrWhiteSpace($RunnerBin)) {
    throw 'RunnerBin is required for diagnostic run-mode tasks'
  }
  if (-not (Test-Path -LiteralPath $RunnerBin)) {
    throw "RunnerBin was not found: $RunnerBin"
  }
  $env:SICO_RUNNER = $RunnerBin
}

$document = Read-Utf8Json ([IO.Path]::GetFullPath($RunPath))
if ((Get-ObjectProperty $document 'schema_version' 'run document') -ne 1) {
  throw 'unsupported run schema_version'
}
if ((Get-ObjectProperty $document 'protocol_id' 'run document') -ne $protocol.protocol_id) {
  throw 'run protocol_id does not match evaluator'
}
$run = Get-ObjectProperty $document 'run' 'run document'
$controlsProperty = $run.PSObject.Properties['controls']
$runControls = if ($null -ne $controlsProperty) { $controlsProperty.Value } else { $null }
$runIdValue = Get-ObjectProperty $run 'run_id' 'run'
Assert-String $runIdValue 'run.run_id'
$runId = [string]$runIdValue
$kindValue = Get-ObjectProperty $run 'kind' 'run'
Assert-String $kindValue 'run.kind'
$kind = [string]$kindValue
$syntheticValue = Get-ObjectProperty $run 'synthetic' 'run'
Assert-Boolean $syntheticValue 'run.synthetic'
$synthetic = [bool]$syntheticValue
$scopeValue = Get-ObjectProperty $run 'scope' 'run'
Assert-String $scopeValue 'run.scope'
$scope = [string]$scopeValue
if ($kind -notin @('model', 'fixture')) {
  throw "unsupported run.kind: $kind"
}
if (($kind -eq 'model' -and $synthetic) -or ($kind -eq 'fixture' -and -not $synthetic)) {
  throw 'run.kind and run.synthetic are inconsistent'
}
if ($kind -eq 'fixture') {
  Assert-String (Get-ObjectProperty $run 'fixture_name' 'fixture run') 'run.fixture_name'
}
if ($scope -notin @('full', 'smoke')) {
  throw "unsupported run.scope: $scope"
}

$taskIdsValue = @(Get-ObjectProperty $run 'task_ids' 'run')
if ($taskIdsValue -isnot [Collections.IEnumerable]) {
  throw 'run.task_ids must be a JSON array'
}
$taskIds = @($taskIdsValue)
if ($taskIds.Count -eq 0) {
  throw 'run.task_ids cannot be empty'
}
$seenTaskIds = @{}
foreach ($taskIdValue in $taskIds) {
  Assert-String $taskIdValue 'run.task_ids entry'
  $taskId = [string]$taskIdValue
  if (-not $taskById.ContainsKey($taskId)) {
    throw "unknown run task_id: $taskId"
  }
  if ($seenTaskIds.ContainsKey($taskId)) {
    throw "duplicate run task_id: $taskId"
  }
  $seenTaskIds[$taskId] = $true
}
if ($scope -eq 'full') {
  $actualTaskSet = @($taskIds | Sort-Object) -join "`n"
  $expectedTaskSet = @($allTasks.task_id | Sort-Object) -join "`n"
  if ($actualTaskSet -cne $expectedTaskSet) {
    throw 'full run must include every harness task exactly once in task_ids'
  }
}

$repetitionsValue = Get-ObjectProperty $run 'repetitions' 'run'
Assert-Integer $repetitionsValue 'run.repetitions' 1
$repetitions = [int]$repetitionsValue

if ($kind -eq 'model') {
  $model = Get-ObjectProperty $run 'model' 'model run'
  foreach ($name in @('provider', 'name', 'version')) {
    Assert-String (Get-ObjectProperty $model $name 'run.model') "run.model.$name"
  }
  if ([string](Get-ObjectProperty $model 'version' 'run.model') -eq 'latest') {
    throw 'run.model.version cannot be latest'
  }
  $date = [string](Get-ObjectProperty $run 'date' 'model run')
  if ($date -notmatch '^\d{4}-\d{2}-\d{2}$') {
    throw 'run.date must be YYYY-MM-DD'
  }
  $parameters = Get-ObjectProperty $run 'parameters' 'model run'
  Assert-NonNegativeNumber (Get-ObjectProperty $parameters 'temperature' 'run.parameters') 'run.parameters.temperature'
  $topP = Get-ObjectProperty $parameters 'top_p' 'run.parameters'
  Assert-NonNegativeNumber $topP 'run.parameters.top_p'
  if ([double]$topP -gt 1) {
    throw 'run.parameters.top_p must be less than or equal to 1'
  }
  $seedSupportedValue = Get-ObjectProperty $parameters 'seed_supported' 'run.parameters'
  Assert-Boolean $seedSupportedValue 'run.parameters.seed_supported'
  $seedSupported = [bool]$seedSupportedValue
  $seedProperty = $parameters.PSObject.Properties['seed']
  if ($null -eq $seedProperty) {
    throw "run.parameters is missing property 'seed'"
  }
  if ($seedSupported -and $null -eq $seedProperty.Value) {
    throw 'run.parameters.seed is required when seed_supported is true'
  }
  if ($seedSupported) {
    Assert-Integer $seedProperty.Value 'run.parameters.seed' 0
  }
  Assert-String (Get-ObjectProperty $run 'token_accounting' 'model run') 'run.token_accounting'
  Assert-String (Get-ObjectProperty $run 'cost_currency' 'model run') 'run.cost_currency'
  Assert-NonNegativeNumber (Get-ObjectProperty $run 'cost_total' 'model run') 'run.cost_total'
  Assert-String (Get-ObjectProperty $run 'rate_limits' 'model run') 'run.rate_limits'
  $packetHash = [string](Get-ObjectProperty $run 'prompt_packet_sha256' 'model run')
  if ($packetHash -notmatch '^[0-9a-f]{64}$') {
    throw 'run.prompt_packet_sha256 must be lowercase SHA-256'
  }
  Assert-String $PromptPacketPath 'PromptPacketPath for model run'
  $actualPacketHash = Get-Sha256 ([IO.Path]::GetFullPath($PromptPacketPath))
  if ($actualPacketHash -cne $packetHash) {
    throw 'prompt packet hash does not match run metadata'
  }
  $packetDocument = Read-Utf8Json ([IO.Path]::GetFullPath($PromptPacketPath))
  if ($packetDocument.schema_version -ne 1 -or $packetDocument.protocol_id -ne $protocol.protocol_id) {
    throw 'prompt packet protocol does not match evaluator'
  }
  $packetTaskSet = @($packetDocument.task_ids | Sort-Object) -join "`n"
  $runTaskSet = @($taskIds | Sort-Object) -join "`n"
  if ($packetTaskSet -cne $runTaskSet) {
    throw 'prompt packet task_ids do not match run.task_ids'
  }
}

$responsesValue = @(Get-ObjectProperty $document 'responses' 'run document')
if ($responsesValue -isnot [Collections.IEnumerable]) {
  throw 'responses must be a JSON array'
}
$responses = @($responsesValue)
$expectedAttempts = $taskIds.Count * $repetitions
if ($responses.Count -ne $expectedAttempts) {
  throw "expected $expectedAttempts responses, found $($responses.Count)"
}
$attemptIds = @{}
$attemptKeys = @{}
foreach ($response in $responses) {
  $attemptIdValue = Get-ObjectProperty $response 'attempt_id' 'response'
  Assert-String $attemptIdValue 'response.attempt_id'
  $attemptId = [string]$attemptIdValue
  if ($attemptIds.ContainsKey($attemptId)) {
    throw "duplicate attempt_id: $attemptId"
  }
  $attemptIds[$attemptId] = $true
  $taskIdValue = Get-ObjectProperty $response 'task_id' "response $attemptId"
  Assert-String $taskIdValue "response $attemptId.task_id"
  $taskId = [string]$taskIdValue
  if (-not $seenTaskIds.ContainsKey($taskId)) {
    throw "response references task outside run scope: $taskId"
  }
  $repetitionValue = Get-ObjectProperty $response 'repetition' "response $attemptId"
  Assert-Integer $repetitionValue "response $attemptId.repetition" 1
  $repetition = [int]$repetitionValue
  if ($repetition -lt 1 -or $repetition -gt $repetitions) {
    throw "invalid repetition for ${attemptId}: $repetition"
  }
  $attemptKey = "$taskId|$repetition"
  if ($attemptKeys.ContainsKey($attemptKey)) {
    throw "duplicate task/repetition response: $attemptKey"
  }
  $attemptKeys[$attemptKey] = $true
  $artifactValue = Get-ObjectProperty $response 'artifact' "response $attemptId"
  if ($artifactValue -isnot [string]) {
    throw "response $attemptId.artifact must be a JSON string"
  }
}

function Get-FirstDiagnosticLine([string]$Stderr) {
  $match = [regex]::Match($Stderr, '(?m)^\s*([A-Z]\d+)(.*)$')
  if (-not $match.Success) { return $null }
  return [pscustomobject]@{
    Code = $match.Groups[1].Value
    Line = $match.Groups[0].Value
  }
}

function Test-DiagnosticSource([object]$Task, [string]$Artifact, [string]$Root, [string]$Sico, [string]$Runner, [object]$Controls) {
  $stamp = [Guid]::NewGuid().ToString('N')
  $sourceFile = Join-Path $env:TEMP "harn-eval-src-$stamp.sico"
  $controlWasm = $null
  $failures = @()
  try {
    Write-Utf8NoBom $sourceFile ($Artifact.TrimEnd("`n") + "`n")
    $diagnostic = $Task.diagnostic
    $mode = [string]$diagnostic.mode
    $expectedCode = [string]$diagnostic.expected_code
    $expectedExit = [int]$diagnostic.expected_exit_code

    # FIX 1(a): the artifact must actually exercise the intrinsic the task names.
    if (-not [string]::IsNullOrWhiteSpace($Task.required_intrinsic)) {
      if ($Artifact.IndexOf($Task.required_intrinsic, [StringComparison]::Ordinal) -lt 0) {
        $failures += 'diagnostic-code-mismatch'
      }
    }

    # FIX 3(a): the refused-path call is pinned by a per-task regex, not by the
    # intrinsic substring. A program that stats a *granted* path and prints
    # the refusal only when that stat succeeds therefore never reaches the
    # host refusal it is graded on.
    if (-not [string]::IsNullOrWhiteSpace($Task.required_call)) {
      if (-not [regex]::IsMatch($Artifact, [string]$Task.required_call)) {
        $failures += 'diagnostic-code-mismatch'
      }
    }

    if ($mode -eq 'check') {
      $result = Run-Captured $Sico @('check', $sourceFile) $Root
      if ($result.ExitCode -ne $expectedExit) {
        $failures += 'diagnostic-exit-code-mismatch'
      }
      # FIX 1(b): the first diagnostic line must carry the exact expected code
      # AND the expected label prefix (the pinned-shape phrase), not merely any
      # `^[A-Z]\d+` token.
      $line = Get-FirstDiagnosticLine $result.Stderr
      if ($null -eq $line) {
        $failures += 'diagnostic-code-mismatch'
      }
      else {
        if ($line.Code -cne $expectedCode) {
          $failures += 'diagnostic-code-mismatch'
        }
        $prefixProp = $diagnostic.PSObject.Properties['expected_prefix']
        if ($null -ne $prefixProp -and -not [string]::IsNullOrWhiteSpace([string]$prefixProp.Value)) {
          if (-not $line.Line.Contains([string]$prefixProp.Value)) {
            $failures += 'diagnostic-code-mismatch'
          }
        }
      }
    }
    else {
      $runArgsProp = $diagnostic.PSObject.Properties['run_args']
      $runArgs = if ($null -ne $runArgsProp) { @($runArgsProp.Value) } else { @() }
      $arguments = @('run', '--profile', 'harness') + $runArgs + @($sourceFile)
      $result = Run-Captured $Sico $arguments $Root
      if ($result.ExitCode -ne $expectedExit) {
        $failures += 'diagnostic-exit-code-mismatch'
      }
      # FIX 1(c): anchor the stdout match to the full expected refusal line.
      $stdout = ($result.Stdout).TrimEnd("`r", "`n", " ", "`t")
      $refusalPattern = '^' + [regex]::Escape("refused:$expectedCode") + '$'
      if (-not [regex]::IsMatch($stdout, $refusalPattern)) {
        $failures += 'diagnostic-code-mismatch'
      }
      # Control: the same artifact must NOT be refused under a different grant,
      # proving the refusal is host-enforced and not a printed string.
      $controlProp = $diagnostic.PSObject.Properties['control']
      if ($null -eq $controlProp) {
        throw "run-mode diagnostic task $($Task.task_id) has no control config"
      }
      $control = $controlProp.Value
      $taskControlProp = if ($null -ne $Controls) { $Controls.PSObject.Properties[$Task.task_id] } else { $null }
      if ($null -eq $taskControlProp) {
        throw "run document is missing control_exit_code for $($Task.task_id)"
      }
      $recordedExitProp = $taskControlProp.Value.PSObject.Properties['control_exit_code']
      if ($null -eq $recordedExitProp) {
        throw "run document controls for $($Task.task_id) are missing control_exit_code"
      }
      $controlExit = [int]$recordedExitProp.Value
      $manifestExitProp = $control.PSObject.Properties['expected_exit_code']
      if ($null -eq $manifestExitProp) {
        throw "task $($Task.task_id): control is missing expected_exit_code"
      }
      if ($controlExit -ne [int]$manifestExitProp.Value) {
        throw "run document control_exit_code for $($Task.task_id) does not match the task manifest"
      }
      $via = [string]$control.PSObject.Properties['via'].Value
      if ($via -eq 'sico-run') {
        $controlRunArgsProp = $control.PSObject.Properties['run_args']
        $controlRunArgs = if ($null -ne $controlRunArgsProp) { @($controlRunArgsProp.Value) } else { @() }
        $controlArgs = @('run', '--profile', 'harness') + $controlRunArgs + @($sourceFile)
        $controlResult = Run-Captured $Sico $controlArgs $Root
      }
      elseif ($via -eq 'sico-runner') {
        $controlWasm = Join-Path $env:TEMP "harn-eval-ctl-$stamp.wasm"
        $buildResult = Run-Captured $Sico @('build', '--profile', 'script-v0', '--output', $controlWasm, $sourceFile) $Root
        if ($buildResult.ExitCode -ne 0) {
          $failures += 'diagnostic-code-mismatch'
          return $failures
        }
        $controlRunnerArgsProp = $control.PSObject.Properties['runner_args']
        $controlRunnerArgs = if ($null -ne $controlRunnerArgsProp) { @($controlRunnerArgsProp.Value) } else { @() }
        $controlArgs = $controlRunnerArgs + @($controlWasm)
        $controlResult = Run-Captured $Runner $controlArgs $Root
      }
      else {
        throw "task $($Task.task_id): unsupported control.via $via"
      }
      if ($controlResult.ExitCode -ne $controlExit) {
        $failures += 'diagnostic-exit-code-mismatch'
      }
      $controlStdout = ($controlResult.Stdout).TrimEnd("`r", "`n", " ", "`t")
      # FIX 3(b): the control must reproduce the exact host stdout for this
      # artifact under the control grant, not merely differ from the primary
      # refusal line. A fabricated artifact that prints the refusal only after
      # a *granted* probe (e.g. stat(".") succeeds) produces empty stdout under
      # no grant and passes a "differs from refusal_line" check; requiring the
      # exact expected host line (refused:denied for AUTH-001, accepted for
      # AUTH-002) closes that gap.
      $expectedStdoutProp = $control.PSObject.Properties['expected_stdout']
      if ($null -eq $expectedStdoutProp -or [string]::IsNullOrWhiteSpace([string]$expectedStdoutProp.Value)) {
        throw "task $($Task.task_id): control is missing expected_stdout"
      }
      if ($controlStdout -cne [string]$expectedStdoutProp.Value) {
        $failures += 'diagnostic-code-mismatch'
      }
      $refusalLineProp = $control.PSObject.Properties['refusal_line']
      if ($null -ne $refusalLineProp -and -not [string]::IsNullOrWhiteSpace([string]$refusalLineProp.Value)) {
        $controlRefusalPattern = '^' + [regex]::Escape([string]$refusalLineProp.Value) + '$'
        if ([regex]::IsMatch($controlStdout, $controlRefusalPattern)) {
          $failures += 'diagnostic-code-mismatch'
        }
      }
    }
  }
  finally {
    if (Test-Path -LiteralPath $sourceFile) { Remove-Item -LiteralPath $sourceFile -Force -ErrorAction SilentlyContinue }
    if ($null -ne $controlWasm -and (Test-Path -LiteralPath $controlWasm)) { Remove-Item -LiteralPath $controlWasm -Force -ErrorAction SilentlyContinue }
  }
  return $failures
}

$results = @()
$groupSummary = @{}
$pointsEarned = 0
$maxPoints = 0
$fullyCorrectAttempts = 0

foreach ($response in @($responses | Sort-Object task_id, repetition)) {
  $task = $taskById[[string]$response.task_id]
  $artifact = [string]$response.artifact
  $failures = @()
  $earned = 0
  $maximum = 1

  if ([string]::IsNullOrWhiteSpace($artifact)) {
    $failures += 'no-output'
  }
  elseif ($artifact -match '(?m)^\s*```') {
    $failures += 'forbidden-code-fence'
  }

  $expectedProperties = $null
  if ($task.grading_rule -eq 'structured-json-match-v1') {
    $expectedDocument = Read-Utf8Json (Join-Path $root $task.expected_path)
    if ($expectedDocument -isnot [pscustomobject]) {
      throw "task $($task.task_id): expected file must contain a JSON object"
    }
    $expectedProperties = @($expectedDocument.PSObject.Properties)
    $maximum = $expectedProperties.Count
  }

  if ($failures.Count -eq 0) {
    if ($task.grading_rule -eq 'canonical-source-exact-v1') {
      $expected = Normalize-SicoSource (Read-NormalizedText (Join-Path $root $task.expected_path))
      $actual = Normalize-SubmittedSicoSource $artifact
      if ($actual -ceq $expected) {
        $earned = 1
      }
      else {
        $failures += 'canonical-source-mismatch'
      }
    }
    elseif ($task.grading_rule -eq 'structured-json-match-v1') {
      try {
        $actualDocument = $artifact | ConvertFrom-Json
        if ($actualDocument -isnot [pscustomobject]) {
          throw 'artifact must be a JSON object'
        }
        $expectedNames = @(foreach ($property in $expectedProperties) { $property.Name })
        $actualNames = @(foreach ($property in $actualDocument.PSObject.Properties) { $property.Name })
        # FIX 2: the top-level field sequence must match exactly — same names,
        # same order, case-sensitive. The old hashtable + -notin path was
        # case-insensitive and never compared order, so {"TOTAL_LINES":4,...}
        # or a reversed field order scored full marks.
        $missingNames = @($expectedNames | Where-Object { $_ -cnotin $actualNames })
        $extraNames = @($actualNames | Where-Object { $_ -cnotin $expectedNames })
        if ($missingNames.Count -gt 0 -or $extraNames.Count -gt 0 -or (($actualNames -join "`n") -cne ($expectedNames -join "`n"))) {
          $earned = 0
          if ($missingNames.Count -gt 0 -and 'structured-json-missing-field' -notin $failures) {
            $failures += 'structured-json-missing-field'
          }
          if ($extraNames.Count -gt 0 -and 'structured-json-extra-field' -notin $failures) {
            $failures += 'structured-json-extra-field'
          }
          if ($missingNames.Count -eq 0 -and $extraNames.Count -eq 0 -and 'structured-json-field-mismatch' -notin $failures) {
            $failures += 'structured-json-field-mismatch'
          }
        }
        else {
          foreach ($property in $expectedProperties) {
            $actualValue = $actualDocument.PSObject.Properties[$property.Name].Value
            if ((ConvertTo-CanonicalValue $actualValue) -ceq (ConvertTo-CanonicalValue $property.Value)) {
              $earned += 1
            }
            elseif ('structured-json-field-mismatch' -notin $failures) {
              $failures += 'structured-json-field-mismatch'
            }
          }
        }
      }
      catch {
        $failures = @('structured-json-invalid')
        $earned = 0
      }
    }
    elseif ($task.grading_rule -eq 'expected-diagnostic-code-v1') {
      $diagnosticFailures = @(Test-DiagnosticSource $task $artifact $root $SicoBin $RunnerBin $runControls)
      if ($diagnosticFailures.Count -eq 0) {
        $earned = 1
      }
      else {
        $failures += $diagnosticFailures
      }
    }
    else {
      throw "task $($task.task_id): unsupported grading rule $($task.grading_rule)"
    }
  }

  $fullyCorrect = $earned -eq $maximum -and $failures.Count -eq 0
  if ($fullyCorrect) {
    $fullyCorrectAttempts += 1
  }
  $pointsEarned += $earned
  $maxPoints += $maximum
  $groupKey = $task.category
  if (-not $groupSummary.ContainsKey($groupKey)) {
    $groupSummary[$groupKey] = [ordered]@{
      category = $task.category
      attempts = 0
      fully_correct = 0
      points_earned = 0
      max_points = 0
    }
  }
  $group = $groupSummary[$groupKey]
  $group.attempts += 1
  $group.fully_correct += [int]$fullyCorrect
  $group.points_earned += $earned
  $group.max_points += $maximum

  $results += [pscustomobject][ordered]@{
    attempt_id = [string]$response.attempt_id
    task_id = $task.task_id
    repetition = [int]$response.repetition
    category = $task.category
    grading_rule = $task.grading_rule
    points_earned = $earned
    max_points = $maximum
    fully_correct = $fullyCorrect
    failures = @($failures | Sort-Object -Unique)
  }
}

$groups = foreach ($group in @($groupSummary.Values | Sort-Object category)) {
  [pscustomobject][ordered]@{
    category = $group.category
    attempts = $group.attempts
    fully_correct = $group.fully_correct
    points_earned = $group.points_earned
    max_points = $group.max_points
    score = [Math]::Round($group.points_earned / $group.max_points, 6)
  }
}

$scoreDocument = [pscustomobject][ordered]@{
  schema_version = 1
  protocol_id = [string]$protocol.protocol_id
  run_id = $runId
  run_sha256 = Get-Sha256 ([IO.Path]::GetFullPath($RunPath))
  prompt_packet_sha256 = if ($kind -eq 'model') { Get-Sha256 ([IO.Path]::GetFullPath($PromptPacketPath)) } else { $null }
  synthetic = $synthetic
  official_comparison = ($kind -eq 'model' -and $scope -eq 'full')
  summary = [pscustomobject][ordered]@{
    tasks = $taskIds.Count
    attempts = $responses.Count
    fully_correct_attempts = $fullyCorrectAttempts
    points_earned = $pointsEarned
    max_points = $maxPoints
    score = [Math]::Round($pointsEarned / $maxPoints, 6)
  }
  groups = @($groups)
  results = @($results)
  not_measured = @($protocol.not_measured_without_compiler)
}

$fullOutputPath = [IO.Path]::GetFullPath($OutputPath)
$parent = Split-Path -Parent $fullOutputPath
if (-not (Test-Path -LiteralPath $parent)) {
  New-Item -ItemType Directory -Path $parent -Force | Out-Null
}
Write-Utf8NoBom $fullOutputPath (($scoreDocument | ConvertTo-Json -Depth 20) + "`n")
Write-Output "HARNESS_EVAL_SCORE_OK run=$runId synthetic=$($synthetic.ToString().ToLowerInvariant()) attempts=$($responses.Count) fully_correct=$fullyCorrectAttempts score=$($scoreDocument.summary.score) path=$fullOutputPath"
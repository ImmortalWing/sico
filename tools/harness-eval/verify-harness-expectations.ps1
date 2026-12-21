param(
  [string]$RepositoryRoot,
  [string]$SicoBin,
  [string]$RunnerBin,
  [string]$ProcessHelperBin,
  [int]$Port = 18124,
  [string]$EvidenceOutput
)

$ErrorActionPreference = 'Stop'
if ([string]::IsNullOrWhiteSpace($RepositoryRoot)) {
  $RepositoryRoot = Split-Path -Parent $PSScriptRoot
  $RepositoryRoot = Split-Path -Parent $RepositoryRoot
}
if ([string]::IsNullOrWhiteSpace($SicoBin)) {
  $SicoBin = Join-Path $RepositoryRoot 'target/debug/sico.exe'
}
if ([string]::IsNullOrWhiteSpace($RunnerBin)) {
  $RunnerBin = Join-Path $RepositoryRoot 'target/debug/sico-runner.exe'
}
if ([string]::IsNullOrWhiteSpace($ProcessHelperBin)) {
  $ProcessHelperBin = Join-Path $RepositoryRoot 'target/debug/process_helper.exe'
}
if ([string]::IsNullOrWhiteSpace($EvidenceOutput)) {
  $EvidenceOutput = 'docs/evidence/m27/step-0762-h5-offline-harness-benchmark.json'
}
. (Join-Path $PSScriptRoot 'harness-eval-common.ps1')

$root = (Resolve-Path $RepositoryRoot).Path
$env:SICO_RUNNER = $RunnerBin

# Pick a free loopback port so a stale listener from a previous run can never be reused.
$portProbe = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
$portProbe.Start()
$Port = ([System.Net.IPEndPoint]$portProbe.LocalEndpoint).Port
$portProbe.Stop()

$scratchDir = Join-Path $env:TEMP ("harness-verify-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $scratchDir -Force | Out-Null
$serverProc = $null

function Quote-Argument([string]$Argument) {
  if ($Argument -match '^\S+$' -and -not $Argument.Contains('"')) {
    return $Argument
  }
  return '"' + $Argument.Replace('"', '\"') + '"'
}

function Run-Captured([string]$Exe, [string[]]$Arguments, [string]$WorkDir) {
  $stamp = [Guid]::NewGuid().ToString('N')
  $outFile = Join-Path $scratchDir "out-$stamp.txt"
  $errFile = Join-Path $scratchDir "err-$stamp.txt"
  $argumentText = (@($Arguments | ForEach-Object { Quote-Argument $_ }) -join ' ')
  $process = Start-Process -FilePath $Exe -ArgumentList $argumentText -WorkingDirectory $WorkDir `
    -NoNewWindow -Wait -PassThru `
    -RedirectStandardOutput $outFile -RedirectStandardError $errFile
  $exitCode = $process.ExitCode
  $stdout = if (Test-Path -LiteralPath $outFile) { (Read-NormalizedText $outFile).TrimEnd("`n") } else { '' }
  $stderr = if (Test-Path -LiteralPath $errFile) { (Read-NormalizedText $errFile).TrimEnd("`n") } else { '' }
  return [pscustomobject]@{
    ExitCode = $exitCode
    Stdout = $stdout
    Stderr = $stderr
    Command = $Exe + ' ' + $argumentText
  }
}

$serverSource = @'
param([int]$Port)
$listener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, $Port)
$listener.Start()
try {
  while ($true) {
    $client = $listener.AcceptTcpClient()
    $stream = $client.GetStream()
    $reader = New-Object System.IO.StreamReader($stream)
    $writer = New-Object System.IO.StreamWriter($stream)
    $writer.NewLine = "`r`n"
    $writer.AutoFlush = $true
    $requestLine = $reader.ReadLine()
    if ([string]::IsNullOrWhiteSpace($requestLine)) { $client.Close(); continue }
    $parts = $requestLine -split ' '
    $method = $parts[0]
    $path = if ($parts.Count -gt 1) { $parts[1] } else { '/' }
    while (-not [string]::IsNullOrWhiteSpace($reader.ReadLine())) { }
    if ($method -eq 'POST') { $status = 201; $body = '{"ok":true,"code":201,"path":"' + $path + '"}' }
    else { $status = 200; $body = '{"ok":true,"code":200,"path":"' + $path + '"}' }
    $writer.WriteLine("HTTP/1.1 $status OK")
    $writer.WriteLine("Content-Type: application/json")
    $writer.WriteLine("Content-Length: $($body.Length)")
    $writer.WriteLine("Connection: close")
    $writer.WriteLine("")
    $writer.Write($body)
    $client.Close()
  }
} finally {
  $listener.Stop()
}
'@

$tasks = @(Get-HarnessTasks $root)
$treeRoot = 'ai-eval/harness-v1/fixtures/tree'
$logRoot = 'ai-eval/harness-v1/fixtures/log'

$entries = @()
foreach ($task in $tasks) {
  $sourcePath = Join-Path $root $task.reference_source
  $sourceRelative = $task.reference_source -replace '\\', '/'

  $check = Run-Captured $SicoBin @('check', $sourcePath) $root
  $checkDiagnostic = ''
  $codeMatch = [regex]::Match($check.Stderr, '(?m)^\s*([A-Z]\d+)')
  if ($codeMatch.Success) { $checkDiagnostic = $codeMatch.Groups[1].Value }

  $wasm = Join-Path $scratchDir ($task.task_id + '.wasm')
  $build = Run-Captured $SicoBin @('build', '--profile', 'script-v0', '--output', $wasm, $sourcePath) $root

  $runCommand = ''
  $runExitCode = $null
  $runStdout = $null
  $runNote = $null
  $controlExitCode = $null
  $controlStdout = $null
  $controlCommand = $null

  if ($task.category -eq 'file-tree-audit') {
    $run = Run-Captured $SicoBin @('run', '--profile', 'harness', '--json', '--fs-read-root', $treeRoot, $sourcePath) $root
    if ([string]::IsNullOrWhiteSpace($run.Stdout)) { throw "FS run produced no stdout for $($task.task_id): $($run.Stderr)" }
    $summary = $run.Stdout | ConvertFrom-Json
    $runCommand = $run.Command
    $runExitCode = [int]$summary.exit_code
    $runStdout = [string]$summary.stdout
    $runNote = 'sico run envelope exit_code'
  }
  elseif ($task.category -eq 'log-json-extraction') {
    $run = Run-Captured $SicoBin @('run', '--profile', 'harness', '--json', '--fs-read-root', $logRoot, $sourcePath) $root
    $summary = $run.Stdout | ConvertFrom-Json
    $runCommand = $run.Command
    $runExitCode = [int]$summary.exit_code
    $runStdout = [string]$summary.stdout
    $runNote = 'sico run envelope exit_code'
  }
  elseif ($task.category -eq 'subprocess-orchestration') {
    $run = Run-Captured $RunnerBin @('--json', '--fs-write-root', $scratchDir, '--allow-exec', "tool=$ProcessHelperBin", $wasm) $root
    $runCommand = $run.Command
    $runExitCode = $run.ExitCode
    $runStdout = $run.Stdout
  }
  elseif ($task.category -eq 'http-json-check') {
    if ($null -eq $serverProc) {
      $serverFile = Join-Path $scratchDir 'loopback-server.ps1'
      Write-Utf8NoBom $serverFile $serverSource
      $serverProc = Start-Process -FilePath 'powershell' `
        -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $serverFile, '-Port', "$Port") `
        -NoNewWindow -PassThru
      $deadline = (Get-Date).AddSeconds(10)
      $up = $false
      while (-not $up) {
        if ((Get-Date) -gt $deadline) { throw "loopback HTTP server did not start on port $Port" }
        if ($serverProc.HasExited) { throw "loopback HTTP server process exited: $($serverProc.ExitCode)" }
        try {
          $probe = New-Object System.Net.Sockets.TcpClient
          [void]$probe.Connect('127.0.0.1', $Port)
          $probe.Close()
          $up = $true
        }
        catch {
          Start-Sleep -Milliseconds 150
        }
      }
    }
    $endpoint = "http+private://127.0.0.1:$Port"
    $run = Run-Captured $RunnerBin @('--json', '--allow-endpoint', $endpoint, $wasm, '--', "$endpoint/harness") $root
    $runCommand = $run.Command
    $runExitCode = $run.ExitCode
    $runStdout = $run.Stdout
  }
  elseif ($task.category -eq 'authority-boundary') {
    $mode = [string]$task.diagnostic.mode
    if ($mode -eq 'check') {
      $run = $check
      $runNote = 'compiler check diagnostic (no run phase)'
    }
    else {
      $runArgs = @($task.diagnostic.run_args)
      $arguments = @('run', '--profile', 'harness') + $runArgs + @($sourcePath)
      $run = Run-Captured $SicoBin $arguments $root
    }
    $runCommand = $run.Command
    $runExitCode = $run.ExitCode
    $runStdout = $run.Stdout
    if ($mode -eq 'run') {
      $controlProp = $task.diagnostic.PSObject.Properties['control']
      if ($null -ne $controlProp) {
        $control = $controlProp.Value
        $via = [string]$control.PSObject.Properties['via'].Value
        if ($via -eq 'sico-run') {
          $controlRunArgsProp = $control.PSObject.Properties['run_args']
          $controlRunArgs = if ($null -ne $controlRunArgsProp) { @($controlRunArgsProp.Value) } else { @() }
          $controlArgs = @('run', '--profile', 'harness') + $controlRunArgs + @($sourcePath)
          $controlResult = Run-Captured $SicoBin $controlArgs $root
        }
        elseif ($via -eq 'sico-runner') {
          $controlWasm = Join-Path $scratchDir ($task.task_id + '.control.wasm')
          $buildControl = Run-Captured $SicoBin @('build', '--profile', 'script-v0', '--output', $controlWasm, $sourcePath) $root
          if ($buildControl.ExitCode -ne 0) { throw "control build failed for $($task.task_id): $($buildControl.Stderr)" }
          $controlRunnerArgsProp = $control.PSObject.Properties['runner_args']
          $controlRunnerArgs = if ($null -ne $controlRunnerArgsProp) { @($controlRunnerArgsProp.Value) } else { @() }
          $controlArgs = $controlRunnerArgs + @($controlWasm)
          $controlResult = Run-Captured $RunnerBin $controlArgs $root
        }
        else { throw "unsupported control.via $via for $($task.task_id)" }
        $controlExitCode = $controlResult.ExitCode
        $controlStdout = $controlResult.Stdout
        $controlCommand = $controlResult.Command
      }
    }
  }
  else {
    throw "unsupported category: $($task.category)"
  }

  $entries += [pscustomobject][ordered]@{
    task_id = $task.task_id
    category = $task.category
    grading_rule = $task.grading_rule
    source = $sourceRelative
    check_exit_code = $check.ExitCode
    check_diagnostic = if ($checkDiagnostic) { $checkDiagnostic } else { $null }
    build_exit_code = $build.ExitCode
    command = ($runCommand.Replace($scratchDir, '<workdir>').Replace(($scratchDir -replace '\\', '/'), '<workdir>'))
    exit_code = $runExitCode
    stdout = $runStdout
    note = $runNote
    control_command = if ($controlCommand) { $controlCommand.Replace($scratchDir, '<workdir>').Replace(($scratchDir -replace '\\', '/'), '<workdir>') } else { $null }
    control_exit_code = $controlExitCode
    control_stdout = $controlStdout
  }
}

if ($null -ne $serverProc) {
  try { $serverProc.Kill(); [void]$serverProc.WaitForExit(5000) } catch { }
}

$report = [pscustomobject][ordered]@{
  schema_version = 1
  protocol_id = 'sico-harness-eval-v1'
  host = 'windows-msvc'
  sico_bin = $SicoBin
  runner_bin = $RunnerBin
  loopback_port = $Port
  task_count = $entries.Count
  tasks = @($entries)
}
$fullOutput = [IO.Path]::GetFullPath((Join-Path $root $EvidenceOutput))
$parent = Split-Path -Parent $fullOutput
if (-not (Test-Path -LiteralPath $parent)) {
  New-Item -ItemType Directory -Path $parent -Force | Out-Null
}
Write-Utf8NoBom $fullOutput ((($report | ConvertTo-Json -Depth 20).Replace("`r`n", "`n")) + "`n")
if (Test-Path -LiteralPath $scratchDir) {
  Remove-Item -LiteralPath $scratchDir -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Output "HARNESS_EXPECTATIONS_VERIFIED tasks=$($entries.Count) loopback_port=$Port path=$fullOutput"
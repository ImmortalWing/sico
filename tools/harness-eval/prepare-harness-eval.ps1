param(
  [Parameter(Mandatory = $true)]
  [string]$OutputPath,
  [ValidateSet('file-tree-audit', 'subprocess-orchestration', 'log-json-extraction', 'http-json-check', 'authority-boundary')]
  [string[]]$Category,
  [string]$RepositoryRoot
)

$ErrorActionPreference = 'Stop'
$hasCategoryFilter = $PSBoundParameters.ContainsKey('Category')
if ([string]::IsNullOrWhiteSpace($RepositoryRoot)) {
  $RepositoryRoot = Split-Path -Parent $PSScriptRoot
  $RepositoryRoot = Split-Path -Parent $RepositoryRoot
}
. (Join-Path $PSScriptRoot 'harness-eval-common.ps1')

$root = (Resolve-Path $RepositoryRoot).Path
$protocol = Read-Utf8Json (Join-Path $root 'ai-eval/harness-v1/protocol.json')
if ([string]$protocol.protocol_id -ne 'sico-harness-eval-v1') {
  throw "unexpected protocol_id: $($protocol.protocol_id)"
}
$tasks = @(Get-HarnessTasks $root)
if ($hasCategoryFilter) {
  $tasks = @($tasks | Where-Object { $_.category -in $Category })
}
if ($tasks.Count -eq 0) {
  throw 'filters selected no tasks'
}

$guide = (Read-NormalizedText (Join-Path $root 'ai-eval/harness-v1/guides/harness-scripting.md')).Trim()

$packets = foreach ($task in $tasks) {
  $parts = @(
    "Harness scripting guide:",
    $guide,
    "",
    "Task:",
    $task.prompt
  )
  $userPrompt = ($parts -join "`n") + "`n"

  $packet = [pscustomobject][ordered]@{
    task_id = $task.task_id
    category = $task.category
    grading_rule = $task.grading_rule
    system_prompt = [string]$protocol.system_prompt
    user_prompt = $userPrompt
  }

  # No-leak guard: the packet must not reveal the expected artifact location or content.
  $expectedPath = Join-Path $root $task.expected_path
  if ($task.grading_rule -ne 'expected-diagnostic-code-v1') {
    $expectedContent = Normalize-SicoSource (Read-NormalizedText $expectedPath)
    if ($userPrompt.Contains($expectedContent.TrimEnd("`n"))) {
      throw "task $($task.task_id): prompt leaks the expected artifact content"
    }
  }
  if ($userPrompt.Contains('ai-eval/harness-v1/expected/') -or $userPrompt.Contains('ai-eval/harness-v1/fixtures/')) {
    throw "task $($task.task_id): prompt leaks an artifact or fixture path"
  }

  $packet
}

$packetSet = [pscustomobject][ordered]@{
  schema_version = 1
  protocol_id = [string]$protocol.protocol_id
  task_count = $packets.Count
  task_ids = @($packets.task_id)
  packets = @($packets)
}

$fullOutputPath = [IO.Path]::GetFullPath($OutputPath)
$parent = Split-Path -Parent $fullOutputPath
if (-not (Test-Path -LiteralPath $parent)) {
  New-Item -ItemType Directory -Path $parent -Force | Out-Null
}
$json = $packetSet | ConvertTo-Json -Depth 20
Write-Utf8NoBom $fullOutputPath ($json + "`n")
$hash = Get-Sha256 $fullOutputPath
Write-Output "HARNESS_EVAL_PACKETS_OK tasks=$($packets.Count) sha256=$hash path=$fullOutputPath"
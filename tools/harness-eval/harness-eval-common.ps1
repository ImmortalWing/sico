Set-StrictMode -Version Latest

function Read-Utf8Json([string]$Path) {
  return Get-Content -LiteralPath $Path -Encoding UTF8 -Raw | ConvertFrom-Json
}

function Read-NormalizedText([string]$Path) {
  $text = [IO.File]::ReadAllText($Path, [Text.Encoding]::UTF8)
  return $text.Replace("`r`n", "`n").Replace("`r", "`n")
}

function Remove-SicoMetadata([string]$Text) {
  $lines = $Text -split "`n"
  $kept = foreach ($line in $lines) {
    if ($line -notmatch '^// (case|syntax|expect|semantics|mutation|source-case|recovery):') {
      $line
    }
  }
  return $kept -join "`n"
}

function Normalize-SicoSource([string]$Text) {
  $normalized = $Text.Replace("`r`n", "`n").Replace("`r", "`n")
  $normalized = Remove-SicoMetadata $normalized
  return $normalized.Trim("`n") + "`n"
}

function Normalize-SubmittedSicoSource([string]$Text) {
  $normalized = $Text.Replace("`r`n", "`n").Replace("`r", "`n")
  return $normalized.Trim("`n") + "`n"
}

function Write-Utf8NoBom([string]$Path, [string]$Text) {
  $encoding = New-Object Text.UTF8Encoding($false)
  [IO.File]::WriteAllText($Path, $Text, $encoding)
}

function Get-ObjectProperty([object]$Object, [string]$Name, [string]$Context) {
  $property = $Object.PSObject.Properties[$Name]
  if ($null -eq $property) {
    throw "$Context is missing property '$Name'"
  }
  return $property.Value
}

function ConvertTo-CanonicalValue([object]$Value) {
  if ($null -eq $Value) {
    return 'null'
  }

  if ($Value -is [string] -or $Value -is [char] -or $Value -is [bool] -or
      $Value -is [byte] -or $Value -is [int16] -or $Value -is [int32] -or
      $Value -is [int64] -or $Value -is [decimal] -or $Value -is [double] -or
      $Value -is [single]) {
    return ConvertTo-Json -InputObject $Value -Compress
  }

  if ($Value -is [Collections.IDictionary]) {
    $parts = foreach ($key in @($Value.Keys | Sort-Object)) {
      (ConvertTo-Json -InputObject ([string]$key) -Compress) + ':' + (ConvertTo-CanonicalValue $Value[$key])
    }
    return '{' + ($parts -join ',') + '}'
  }

  if ($Value -is [Collections.IEnumerable]) {
    $items = @($Value | ForEach-Object { ConvertTo-CanonicalValue $_ } | Sort-Object)
    return '[' + ($items -join ',') + ']'
  }

  $objectParts = foreach ($property in @($Value.PSObject.Properties | Sort-Object Name)) {
    (ConvertTo-Json -InputObject $property.Name -Compress) + ':' + (ConvertTo-CanonicalValue $property.Value)
  }
  return '{' + ($objectParts -join ',') + '}'
}

function Get-Sha256([string]$Path) {
  return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Get-HarnessTasks([string]$RepositoryRoot) {
  $root = (Resolve-Path $RepositoryRoot).Path
  $manifests = @(
    'file-tree-audit',
    'subprocess-orchestration',
    'log-json-extraction',
    'http-json-check',
    'authority-boundary'
  )
  $tasks = @()

  foreach ($category in $manifests) {
    $manifest = Read-Utf8Json (Join-Path $root "ai-eval/harness-v1/tasks/$category.json")
    if ($manifest.schema_version -ne 1 -or [string]$manifest.category -ne $category) {
      throw "invalid task manifest header for $category"
    }
    foreach ($entry in @($manifest.tasks)) {
      if ([string]::IsNullOrWhiteSpace([string]$entry.task_id)) {
        throw "task in $category is missing task_id"
      }
      $diagnostic = $entry.PSObject.Properties['diagnostic']
      $requiredIntrinsic = $entry.PSObject.Properties['required_intrinsic']
      $requiredCall = $null
      if ($null -ne $diagnostic) {
        $requiredCall = $diagnostic.Value.PSObject.Properties['required_call']
      }
      $tasks += [pscustomobject][ordered]@{
        task_id = [string]$entry.task_id
        category = $category
        grading_rule = [string]$entry.grading_rule
        prompt = [string]$entry.prompt
        expected_path = [string]$entry.expected
        reference_source = [string]$entry.reference_source
        diagnostic = if ($null -ne $diagnostic) { $diagnostic.Value } else { $null }
        required_intrinsic = if ($null -ne $requiredIntrinsic) { [string]$requiredIntrinsic.Value } else { '' }
        required_call = if ($null -ne $requiredCall) { [string]$requiredCall.Value } else { '' }
      }
    }
  }

  return @($tasks | Sort-Object task_id)
}

# validate-release-gate-contract.ps1
# Checks ONLY mechanically provable properties of the v1.0 release-gate contract
# and the current-decision register. It never attempts to prove semantic
# correctness: whether a requirement is actually met at release time is decided
# by execution evidence, not by this script.
#
# Checks (each failure is a typed one-line message naming the offending id and
# property; exit code is non-zero if any check fails):
#   1. Both files exist and parse as JSON with the expected schema.
#   2. IDs are unique across both files (requirement + gate + decision ids).
#   3. Every referenced path exists (evidence.path and source.path).
#   4. Every evidence locator resolves (L<n>, L<a>-L<b> in line range, or
#      #<text> present verbatim in the file).
#   5. Supersession is closed: every superseded_by is null or names an existing
#      decision id, and following superseded_by never cycles.
#   6. Every release_gate reference is valid: null (decoupled / not a gate) or a
#      gate id present in the contract's gates registry.
#   7. Every status is in the closed status vocabulary.
#   8. Every requirement kind is in the closed kind vocabulary.
#   9. Determinism: requirement, gate and decision ids are strictly ascending.
#  10. source.line (and source_clause.line, when present) is within the cited
#      file's line count.
#  11. Every release requirement names a release_gate; only register rulings
#      may be decoupled (release_gate = null).
#
# Usage:
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools/validate-release-gate-contract.ps1
#   ... -ContractPath release-gate-contract-v1.json -RegisterPath docs/ledger/decision-register-v1.json

param(
    [string]$ContractPath = 'release-gate-contract-v1.json',
    [string]$RegisterPath = 'docs/ledger/decision-register-v1.json'
)

$ErrorActionPreference = 'Stop'

# Closed vocabularies (the validator owns these; the contract file does not embed them).
$StatusVocabulary = @(
    'accepted', 'blocked', 'contract-verified', 'current', 'deferred', 'frozen',
    'green', 'partial', 'proposed', 'red', 'superseded'
)
$KindVocabulary = @(
    'accepted-rfc', 'evidence-level', 'platform', 'semantic-rule-snapshot',
    'signature-status', 'ui-sub-gate', 'verification-scope'
)

$repoRoot = Split-Path -Parent $PSScriptRoot
$contractFile = Join-Path $repoRoot $ContractPath
$registerFile = Join-Path $repoRoot $RegisterPath

$failures = [System.Collections.Generic.List[string]]::new()

function Add-Failure {
    param([string]$Message)
    $failures.Add($Message)
}

function Resolve-RepoPath {
    param([string]$RelativePath)
    return Join-Path $repoRoot $RelativePath
}

function Test-Locator {
    param([string]$FilePath, [string]$Locator)
    if (-not (Test-Path -LiteralPath $FilePath -PathType Leaf)) {
        return @{ ok = $false; reason = 'path does not exist' }
    }
    $lineCount = ([IO.File]::ReadAllLines($FilePath)).Length
    if ($Locator -match '^L(\d+)$') {
        $n = [int]$Matches[1]
        if ($n -ge 1 -and $n -le $lineCount) { return @{ ok = $true } }
        return @{ ok = $false; reason = "line $n out of 1..$lineCount" }
    }
    if ($Locator -match '^L(\d+)-L(\d+)$') {
        $a = [int]$Matches[1]; $b = [int]$Matches[2]
        if ($a -ge 1 -and $a -le $b -and $b -le $lineCount) { return @{ ok = $true } }
        return @{ ok = $false; reason = "range $a-$b out of 1..$lineCount" }
    }
    if ($Locator -match '^#(.*)$') {
        $text = $Matches[1]
        $content = [IO.File]::ReadAllText($FilePath, [Text.Encoding]::UTF8)
        if ($content.Contains($text)) { return @{ ok = $true } }
        return @{ ok = $false; reason = "substring '#$text' not found" }
    }
    return @{ ok = $false; reason = "unknown locator format '$Locator'" }
}

# 1. Parse both files.
if (-not (Test-Path -LiteralPath $contractFile -PathType Leaf)) {
    Add-Failure "CONTRACT_FILE_MISSING contract=$ContractPath"
}
if (-not (Test-Path -LiteralPath $registerFile -PathType Leaf)) {
    Add-Failure "REGISTER_FILE_MISSING register=$RegisterPath"
}
if ($failures.Count -gt 0) {
    $failures | ForEach-Object { Write-Output $_ }
    Write-Output "VALIDATE_RELEASE_GATE_CONTRACT_FAIL failures=$($failures.Count)"
    exit 1
}

$contract = $null
$register = $null
try {
    $contract = ([IO.File]::ReadAllText($contractFile, [Text.Encoding]::UTF8)) | ConvertFrom-Json
} catch {
    Add-Failure "CONTRACT_JSON_INVALID file=$ContractPath error=$($_.Exception.Message)"
}
try {
    $register = ([IO.File]::ReadAllText($registerFile, [Text.Encoding]::UTF8)) | ConvertFrom-Json
} catch {
    Add-Failure "REGISTER_JSON_INVALID file=$RegisterPath error=$($_.Exception.Message)"
}
if ($null -eq $contract -or $null -eq $register) {
    $failures | ForEach-Object { Write-Output $_ }
    Write-Output "VALIDATE_RELEASE_GATE_CONTRACT_FAIL failures=$($failures.Count)"
    exit 1
}

if ($contract.schema -ne 'sico.release-gate-contract.v1') {
    Add-Failure "CONTRACT_SCHEMA contract=$ContractPath schema=$($contract.schema) expected=sico.release-gate-contract.v1"
}
if ($register.schema -ne 'sico.decision-register.v1') {
    Add-Failure "REGISTER_SCHEMA register=$RegisterPath schema=$($register.schema) expected=sico.decision-register.v1"
}

# Build id maps.
$gateIds = @()
foreach ($g in $contract.gates) { $gateIds += [string]$g.id }
$reqIds = @()
foreach ($r in $contract.requirements) { $reqIds += [string]$r.id }
$decIds = @()
foreach ($d in $register.decisions) { $decIds += [string]$d.id }

# 2. Uniqueness across both files.
$allIds = @($reqIds + $gateIds + $decIds)
$seen = @{}
foreach ($id in $allIds) {
    if ($seen.ContainsKey($id)) {
        Add-Failure "DUPLICATE_ID id=$id"
    }
    $seen[$id] = $true
}

# 3. Path existence + 4. locator resolution (contract requirements, gates, register decisions).
function Test-PathAndLocator {
    param([string]$Owner, [string]$FilePath, [string]$Locator)
    $abs = Resolve-RepoPath -RelativePath $FilePath
    if (-not (Test-Path -LiteralPath $abs -PathType Leaf)) {
        Add-Failure "PATH_MISSING id=$Owner path=$FilePath"
        return
    }
    $res = Test-Locator -FilePath $abs -Locator $Locator
    if (-not $res.ok) {
        Add-Failure "LOCATOR_UNRESOLVED id=$Owner path=$FilePath locator=$Locator reason=$($res.reason)"
    }
}

function Test-Source {
    param([string]$Owner, $Src, [string]$FieldName = 'source')
    $abs = Resolve-RepoPath -RelativePath $Src.path
    if (-not (Test-Path -LiteralPath $abs -PathType Leaf)) {
        Add-Failure "SOURCE_PATH_MISSING id=$Owner field=$FieldName path=$($Src.path)"
        return
    }
    $lineCount = ([IO.File]::ReadAllLines($abs)).Length
    $line = [int]$Src.line
    if ($line -lt 1 -or $line -gt $lineCount) {
        Add-Failure "SOURCE_LINE_OUT_OF_RANGE id=$Owner field=$FieldName path=$($Src.path) line=$line file_lines=$lineCount"
    }
}

foreach ($g in $contract.gates) {
    Test-Source -Owner $g.id -Src $g.source -FieldName 'source'
}
foreach ($r in $contract.requirements) {
    Test-PathAndLocator -Owner $r.id -FilePath $r.evidence.path -Locator $r.evidence.locator
    Test-Source -Owner $r.id -Src $r.source -FieldName 'source'
    if ($null -ne $r.source_clause) {
        Test-Source -Owner $r.id -Src $r.source_clause -FieldName 'source_clause'
    }
    # A release requirement must name the release gate it feeds; only register
    # rulings may be decoupled (release_gate = null).
    if ($null -eq $r.release_gate -or ([string]$r.release_gate).Length -eq 0) {
        Add-Failure "RELEASE_GATE_MISSING id=$($r.id)"
    }
}
foreach ($d in $register.decisions) {
    Test-PathAndLocator -Owner $d.id -FilePath $d.evidence.path -Locator $d.evidence.locator
    Test-Source -Owner $d.id -Src $d.source -FieldName 'source'
    if ($null -ne $d.source_clause) {
        Test-Source -Owner $d.id -Src $d.source_clause -FieldName 'source_clause'
    }
}

# 5. Supersession closed (no dangling, no cycle).
$decById = @{}
foreach ($d in $register.decisions) { $decById[[string]$d.id] = $d }
foreach ($d in $register.decisions) {
    $su = $d.superseded_by
    if ($null -eq $su) { continue }
    $suStr = [string]$su
    if ($suStr.Length -eq 0) { continue }
    if (-not $decById.ContainsKey($suStr)) {
        Add-Failure "SUPERSEDED_BY_DANGLING id=$($d.id) superseded_by=$suStr"
        continue
    }
    # Cycle detection following the chain.
    $seenChain = @{}
    $cur = [string]$d.id
    while ($cur -and $decById.ContainsKey($cur)) {
        if ($seenChain.ContainsKey($cur)) {
            Add-Failure "SUPERSESSION_CYCLE id=$($d.id) cycle_at=$cur"
            break
        }
        $seenChain[$cur] = $true
        $next = $decById[$cur].superseded_by
        if ($null -eq $next) { break }
        $cur = [string]$next
    }
}

# 6. release_gate references valid.
$gateSet = @{}
foreach ($g in $contract.gates) { $gateSet[[string]$g.id] = $true }
foreach ($r in $contract.requirements) {
    $rg = $r.release_gate
    if ($null -ne $rg -and -not $gateSet.ContainsKey([string]$rg)) {
        Add-Failure "RELEASE_GATE_INVALID id=$($r.id) release_gate=$rg"
    }
}
foreach ($d in $register.decisions) {
    $rg = $d.release_gate
    if ($null -ne $rg -and -not $gateSet.ContainsKey([string]$rg)) {
        Add-Failure "RELEASE_GATE_INVALID id=$($d.id) release_gate=$rg"
    }
}

# 7. Status vocabulary.
$statusSet = @{}
foreach ($s in $StatusVocabulary) { $statusSet[$s] = $true }
foreach ($r in $contract.requirements) {
    if (-not $statusSet.ContainsKey([string]$r.status)) {
        Add-Failure "STATUS_ILLEGAL id=$($r.id) status=$($r.status)"
    }
}
foreach ($d in $register.decisions) {
    if (-not $statusSet.ContainsKey([string]$d.status)) {
        Add-Failure "STATUS_ILLEGAL id=$($d.id) status=$($d.status)"
    }
}

# 8. Kind vocabulary.
$kindSet = @{}
foreach ($k in $KindVocabulary) { $kindSet[$k] = $true }
foreach ($r in $contract.requirements) {
    if (-not $kindSet.ContainsKey([string]$r.kind)) {
        Add-Failure "KIND_ILLEGAL id=$($r.id) kind=$($r.kind)"
    }
}
foreach ($k in $contract.kinds) {
    if (-not $kindSet.ContainsKey([string]$k)) {
        Add-Failure "KIND_DECLARED_ILLEGAL kind=$k"
    }
}

# 9. Determinism: strictly ascending ids.
function Test-Ascending {
    param([string]$Owner, [array]$Ids)
    $prev = $null
    foreach ($id in $Ids) {
        if ($null -ne $prev -and [string]::CompareOrdinal($prev, $id) -ge 0) {
            Add-Failure "IDS_NOT_SORTED owner=$Owner prev=$prev id=$id"
            break
        }
        $prev = $id
    }
}
Test-Ascending -Owner 'requirements' -Ids $reqIds
Test-Ascending -Owner 'gates' -Ids $gateIds
Test-Ascending -Owner 'decisions' -Ids $decIds

if ($failures.Count -gt 0) {
    $failures | ForEach-Object { Write-Output $_ }
    Write-Output "VALIDATE_RELEASE_GATE_CONTRACT_FAIL failures=$($failures.Count)"
    exit 1
}

Write-Output ("VALIDATE_RELEASE_GATE_CONTRACT_OK requirements={0} gates={1} decisions={2}" -f $reqIds.Count, $gateIds.Count, $decIds.Count)
exit 0

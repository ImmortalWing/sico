param(
    [string]$RepositoryRoot = (Split-Path -Parent $PSScriptRoot),
    [switch]$SelfTest
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path $RepositoryRoot).Path
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$OutputEncoding = [Text.UTF8Encoding]::new($false)

function Read-Required([string]$relativePath) {
    $path = Join-Path $root $relativePath
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "missing required file: $relativePath" }
    return Get-Content -LiteralPath $path -Raw -Encoding UTF8
}

$texts = @{
    goal = Read-Required 'AGENT_GOAL.md'
    agents = Read-Required 'agents.md'
    direction = Read-Required 'DIRECTION.md'
    roadmap = Read-Required 'docs/ROADMAP.md'
    m25 = Read-Required 'docs/plans/M25-release-v1-completion.md'
    plans = Read-Required 'docs/plans/README.md'
    plan = Read-Required 'docs/plans/core-contract-optimization.md'
    status = Read-Required 'docs/STATUS.md'
    steps = Read-Required 'docs/steps/README.md'
    step = Read-Required 'docs/steps/STEP-0659-core-contract-governance-and-validator-alignment.md'
}

function Assert-GovernancePolicy([hashtable]$documents) {
    if ($documents.m25 -notmatch 'v1\.0 release\s+GO/NO-GO' -or
        $documents.m25 -notmatch 'project §13 completion GO/NO-GO' -or
        $documents.m25 -notmatch 'M23 batch 3 is GO' -or
        $documents.m25 -notmatch 'M24 native UI library mechanism is GO' -or
        $documents.m25 -notmatch 'GUI format converter is an external' -or
        $documents.m25 -notmatch 'is not\s+a release gate' -or
        $documents.m25 -match 'M24 native GUI converter is GO') {
        throw 'M25 must gate release on the native UI mechanism, not the external GUI converter'
    }
    if ($documents.roadmap -notmatch 'GUI 格式转换器已外移为外部项目，非发布门' -or
        $documents.direction -notmatch 'M25 v1\.0 发布门只依赖语言核心' -or
        $documents.direction -notmatch 'PRJ-xxxx') {
        throw 'ROADMAP and DIRECTION must preserve the 2026-11-19 external-project boundary'
    }
    if ($documents.plans -notmatch 'M24 native UI library mechanism GO' -or
        $documents.plans -match 'M24 native converter GO') {
        throw 'plans index must not restore the external converter release gate'
    }
    if ([regex]::Matches($documents.goal, '(?m)^#### M19–M22（当前状态登记）\s*$').Count -ne 1 -or
        [regex]::Matches($documents.goal, '(?m)^### 9\. 当前建议执行顺序\s*$').Count -ne 1) {
        throw 'AGENT_GOAL must retain one current-state heading and one execution-order heading'
    }
    foreach ($key in @('goal', 'agents')) {
        if ($documents[$key] -notmatch '未经用户明确要求，不得 commit') {
            throw "$key must require explicit user authorization for commits"
        }
    }
    if ($documents.goal -match '仓库已授权.*push|每个步骤完成后.*自动.*push') {
        throw 'AGENT_GOAL must not grant standing commit/push authorization'
    }
    if ($documents.goal -notmatch '操作约束以 `agents.md` 为准' -or
        $documents.goal -notmatch '更新且已接受的 RFC/ADR') {
        throw 'AGENT_GOAL must state the operational and technical authority order'
    }
    if ($documents.plan -notmatch '严格冻结门保持不变' -or
        $documents.plan -notmatch '先完成 Component 字节变化的全仓影响盘点' -or
        $documents.plan -notmatch '必须先有正式 RFC/ADR') {
        throw 'optimization plan must preserve strict gates and RFC/ADR preconditions'
    }
    if ($documents.status -notmatch 'STEP-0659' -or
        $documents.steps -notmatch '\[STEP-0659\]\(\./STEP-0659-core-contract-governance-and-validator-alignment\.md\)') {
        throw 'STATUS and steps index must retain STEP-0659 registration'
    }
}

Assert-GovernancePolicy $texts

$stepMatches = @(Get-ChildItem -LiteralPath (Join-Path $root 'docs/steps') -Filter 'STEP-0659-*.md' -File)
if ($stepMatches.Count -ne 1) { throw "STEP-0659 must have exactly one execution record; found $($stepMatches.Count)" }
if ($stepMatches[0].Name -ne 'STEP-0659-core-contract-governance-and-validator-alignment.md') {
    throw 'STEP-0659 execution record filename does not match the registered step'
}
if ($texts.step -notmatch '(?m)^> status: (in-progress|complete)\s*$' -or
    $texts.step -notmatch 'validate-step-0124\.ps1 -SelfTest' -or
    $texts.step -notmatch 'validate-step-0659\.ps1') {
    throw 'STEP-0659 record must declare status and reproducible validation commands'
}

if ($SelfTest) {
    function Assert-MutationRejected([string]$name, [string]$key, [string]$before, [string]$after) {
        $mutated = @{}
        foreach ($entry in $texts.Keys) { $mutated[$entry] = $texts[$entry] }
        $mutated[$key] = $mutated[$key].Replace($before, $after)
        if ($mutated[$key] -eq $texts[$key]) { throw "self-test mutation did not apply: $name" }
        $rejected = $false
        try { Assert-GovernancePolicy $mutated } catch { $rejected = $true }
        if (-not $rejected) { throw "governance validator accepted forbidden mutation: $name" }
    }
    Assert-MutationRejected 'M25-converter-gate' 'm25' 'M24 native UI library mechanism is GO' 'M24 native GUI converter is GO'
    Assert-MutationRejected 'plans-index-converter-gate' 'plans' 'M24 native UI library mechanism GO' 'M24 native converter GO'
    Assert-MutationRejected 'root-duplicate-state' 'goal' '#### M19–M22（当前状态登记）' "#### M19–M22（当前状态登记）`n`n#### M19–M22（当前状态登记）"
    Assert-MutationRejected 'root-duplicate-order' 'goal' '### 9. 当前建议执行顺序' "### 9. 当前建议执行顺序`n`n### 9. 当前建议执行顺序"
    Assert-MutationRejected 'root-auto-commit' 'goal' '未经用户明确要求，不得 commit 或 push' '每个步骤完成后自动 commit 并 push'
    Assert-MutationRejected 'agent-auto-commit' 'agents' '未经用户明确要求，不得 commit' '仓库已授权自动 commit'
    Assert-MutationRejected 'missing-status-registration' 'status' $texts.status ''
    Assert-MutationRejected 'missing-steps-registration' 'steps' '[STEP-0659](./STEP-0659-core-contract-governance-and-validator-alignment.md)' '[STEP-0659-removed](./removed.md)'
    Assert-MutationRejected 'direction-converter-gate' 'direction' 'M25 v1.0 发布门只依赖语言核心' 'M25 v1.0 发布门依赖外部 GUI 转换器'
    Write-Output 'STEP_0659_NEGATIVE_OK cases=M25-converter-gate,plans-index-converter-gate,root-duplicate-state,root-duplicate-order,root-auto-commit,agent-auto-commit,missing-status-registration,missing-steps-registration,direction-converter-gate'
} else {
    Write-Output 'STEP_0659_OK governance=aligned m25=native-ui-mechanism step-records=1 authorization=explicit'
}

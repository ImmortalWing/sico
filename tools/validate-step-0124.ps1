param(
    [string]$RepositoryRoot = (Split-Path -Parent $PSScriptRoot),
    [switch]$SelfTest
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path $RepositoryRoot).Path
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$OutputEncoding = [Text.UTF8Encoding]::new($false)

$plans = @(
    'M14-application-ready-language.md',
    'M15-web-ui-platform.md',
    'M16-native-automation-host.md',
    'M17-vision-ml-ecosystem.md',
    'M18-ai-application-pilots.md',
    'M19-production-engineering.md',
    'M20-platform-breadth-language-v1.md',
    'M21-developer-experience-and-stdlib.md',
    'M22-compiler-self-host.md',
    'M23-language-v1-batch-3.md',
    'M24-vision-closure-gui-application-pilot.md',
    'M25-release-v1-completion.md',
    'M26-pdf-document-processing.md',
    'M27-harness-ai-script-orchestration.md',
    'M28-native-ui-interaction-motion-controls.md'
)
foreach ($plan in $plans) {
    $path = Join-Path $root "docs\plans\$plan"
    if (-not (Test-Path -LiteralPath $path)) { throw "missing application roadmap plan: $plan" }
    $text = Get-Content -LiteralPath $path -Raw -Encoding UTF8
    foreach ($section in 'Entry gate', 'Non-goals', 'Exit gates') {
        if ($text -notlike "*$section*") { throw "$plan is missing section: $section" }
    }
    if ($text -notlike '*no STEP numbers reserved*') { throw "$plan must keep implementation STEP numbers unreserved" }
}

$bootstrapAdrPath = Join-Path $root 'docs\adr\ADR-0015-compiler-bootstrap-closure-v0.md'
if (-not (Test-Path -LiteralPath $bootstrapAdrPath)) { throw 'missing accepted M22 bootstrap ADR-0015' }
$bootstrapAdr = Get-Content -LiteralPath $bootstrapAdrPath -Raw -Encoding UTF8
foreach ($needle in 'status: accepted', 'A == B == C', 'Rust compiler remains', 'RFC-0015 canonical', 'cold and warm wall time') {
    if ($bootstrapAdr -notlike "*$needle*") { throw "ADR-0015 missing bootstrap contract: $needle" }
}
$m22Plan = Get-Content -LiteralPath (Join-Path $root 'docs\plans\M22-compiler-self-host.md') -Raw -Encoding UTF8
if ($m22Plan -notmatch '(?m)^\| 5 \| Bootstrap architecture ADR accepted[^\r\n]*\*\*satisfied\*\*[^\r\n]*ADR-0015') {
    throw 'M22 plan must record bootstrap ADR-0015 entry condition closure'
}

$roadmap = Get-Content (Join-Path $root 'docs\ROADMAP.md') -Raw -Encoding UTF8
$headings = @(
    '## M14: Application-ready language baseline',
    '## M15: Web platform and UI controls',
    '## M16: Native Automation Host',
    '## M17: Vision and model package ecosystem',
    '## M18: Representative AI applications and external pilots',
    '## M19: Production engineering and release readiness',
    '## M20: Cross-platform runtime, language v1 and completion audit',
    '## M21: Developer experience, standard-library batch 2 and ecosystem activation',
    '## M22: Compiler self-host track',
    '## M23: Language v1 batch 3 — expression ergonomics',
    '## M24: Vision closure and GUI application pilot',
    '## M25: Release v1.0 — platform breadth, completion audit and product exit',
    '## M26: PDF document processing',
    '## M27: Harness-AI script and orchestration profile（planned; 2026-12-14）',
    '## M28: Native UI interaction, motion engine and extended controls（planned; 2026-12-14）'
)
$previous = -1
foreach ($heading in $headings) {
    $index = $roadmap.IndexOf($heading, [StringComparison]::Ordinal)
    if ($index -lt 0 -or $index -le $previous) { throw "roadmap milestone missing or out of order: $heading" }
    $previous = $index
}
foreach ($needle in @(
        'M12 full GO + M13 closure',
        'M14 application-ready language',
        'M16 Native Automation',
        'M17 vision packages',
        '非玩具搜索算法',
        'M23 language v1 batch 3',
        'M24 native UI library mechanism',
        'M25 v1.0 release verdict',
        'M26 PDF tools'
    )) {
    if ($roadmap -notlike "*$needle*") { throw "roadmap invariant missing: $needle" }
}

$planIndex = Get-Content (Join-Path $root 'docs\plans\README.md') -Raw -Encoding UTF8
$docsIndex = Get-Content (Join-Path $root 'docs\README.md') -Raw -Encoding UTF8
foreach ($plan in $plans) {
    if ($planIndex -notlike "*$plan*" -or $docsIndex -notlike "*$plan*") {
        throw "plan is not linked from both indexes: $plan"
    }
}

$direction = Get-Content (Join-Path $root 'DIRECTION.md') -Raw -Encoding UTF8
$development = Get-Content (Join-Path $root 'DEVELOPMENT.md') -Raw -Encoding UTF8
$goal = Get-Content (Join-Path $root 'AGENT_GOAL.md') -Raw -Encoding UTF8
if ($direction -notlike '*所有者于 2026-09-04 进一步确认应用层节奏*') { throw 'owner roadmap decision is missing from DIRECTION.md' }
foreach ($heading in 'M14：Application-ready Language Baseline', 'M16：Native Automation Host', 'M18：Representative AI Applications') {
    if ($development -notlike "*$heading*") { throw "DEVELOPMENT milestone missing: $heading" }
}
foreach ($heading in 'M14：应用就绪语言基线', 'M16：Native Automation Host', 'M18：代表性 AI 应用与外部试点') {
    if ($goal -notlike "*$heading*") { throw "AGENT_GOAL milestone missing: $heading" }
}

$routeTexts = @{
    m22 = $m22Plan
    route = Get-Content (Join-Path $root 'docs\plans\M22-M26-route-replan-v1.md') -Raw -Encoding UTF8
    m23 = Get-Content (Join-Path $root 'docs\plans\M23-language-v1-batch-3.md') -Raw -Encoding UTF8
    m24 = Get-Content (Join-Path $root 'docs\plans\M24-vision-closure-gui-application-pilot.md') -Raw -Encoding UTF8
    m25 = Get-Content (Join-Path $root 'docs\plans\M25-release-v1-completion.md') -Raw -Encoding UTF8
    adr17 = Get-Content (Join-Path $root 'docs\adr\ADR-0017-selfhost-data-model-architecture-v0.md') -Raw -Encoding UTF8
    roadmap = $roadmap
    direction = $direction
}
function Assert-CurrentRoute([hashtable]$texts) {
    # Case-project README (案例项目/俄罗斯方块消除) removed by owner directive 2026-11-19;
    # the M14-oracle case-route check no longer applies.
    if ($texts.adr17 -notmatch '(?m)^> - status: accepted \(Option A') {
        throw 'ADR-0017 must record the accepted R0 Option A direction'
    }
    if ($texts.route -notmatch 'A stalled\s+implementation STEP counts' -or
        $texts.route -notmatch 'Starting with W2\s+S3/S4 implementation' -or
        $texts.m22 -notmatch 'A stalled implementation STEP \*\*does count\*\*') {
        throw 'M22 W2 R3 must count stalled implementation STEPs'
    }
    $m23Sequence = [regex]::Match($texts.m23, '(?s)## 9\. Sequencing and dependency map.*').Value
    if ($texts.m23 -notmatch 'Route A after M22 S7 GO or Route B after an M22 R3' -or
        $m23Sequence -notmatch 'Route A' -or $m23Sequence -notmatch 'Route B') {
        throw 'M23 entry and sequencing must retain both implementation routes'
    }
    if ($texts.m24 -notmatch 'gate 2\s+remains NO-GO/deferred' -or
        $texts.m24 -notmatch 'M25 reruns\s+M0–M24') {
        throw 'M24 must defer accelerator gate 2 without real comparison and allow parallel closure'
    }
    if ($texts.m25 -notmatch 'v1\.0 release\s+GO/NO-GO' -or
        $texts.m25 -notmatch 'project §13 completion GO/NO-GO' -or
        $texts.m25 -notmatch 'M23 batch 3 is GO' -or
        $texts.m25 -notmatch 'M24 native UI library mechanism is GO' -or
        $texts.m25 -notmatch 'GUI format converter is an external' -or
        $texts.m25 -notmatch 'is not\s+a release gate' -or
        $texts.m25 -match 'M24 native GUI converter is GO') {
        throw 'M25 must separate release from project completion, gate release on the native UI mechanism, and externalize the GUI converter'
    }
    if ($texts.roadmap -notmatch 'GUI 格式转换器已外移为外部项目，非发布门' -or
        $texts.direction -notmatch 'M25 v1\.0 发布门只依赖语言核心' -or
        $texts.direction -notmatch 'GUI 格式转换器（STEP-0258 重定名）' -or
        $texts.direction -notmatch 'PRJ-xxxx') {
        throw 'ROADMAP and DIRECTION must retain the 2026-11-19 external-project boundary'
    }

    # M27 and M28 are parallel core tracks: neither may block the M25 v1.0 release gate.
    $m27Start = $texts.roadmap.IndexOf('## M27: Harness-AI script and orchestration profile', [StringComparison]::Ordinal)
    $m28Start = $texts.roadmap.IndexOf('## M28: Native UI interaction, motion engine and extended controls', [StringComparison]::Ordinal)
    if ($m27Start -lt 0 -or $m28Start -lt 0 -or $m28Start -le $m27Start) {
        throw 'M27 and M28 must both be registered in ROADMAP, in order'
    }
    $m27Section = $texts.roadmap.Substring($m27Start, $m28Start - $m27Start)
    $m28Section = $texts.roadmap.Substring($m28Start)
    if ($m27Section -notlike '*不阻塞 M25 v1.0 发布门*') {
        throw 'M27 must remain non-blocking to the M25 v1.0 release gate'
    }
    if ($m28Section -notlike '*不阻塞 M25 v1.0 发布门*') {
        throw 'M28 must remain non-blocking to the M25 v1.0 release gate'
    }
}
Assert-CurrentRoute $routeTexts

# Coverage note: the $plans and $headings assertions above (M27/M28 plan file
# existence, section presence, "no STEP numbers reserved", heading presence and
# order) are structural checks that run unconditionally, outside Assert-CurrentRoute,
# and are therefore unreachable by the route-text mutation table below. Their failure
# behaviour is verified directly: renaming the M27 heading, flipping either the M27
# or M28 roadmap needle, deleting the M27 plan file, or stripping "no STEP numbers
# reserved" from the M28 plan each makes the validator throw the expected error.
if ($SelfTest) {
    function Assert-MutationRejected([string]$name, [string]$key, [string]$before, [string]$after) {
        $mutated = @{}
        foreach ($k in $routeTexts.Keys) { $mutated[$k] = $routeTexts[$k] }
        $mutated[$key] = $mutated[$key].Replace($before, $after)
        if ($mutated[$key] -eq $routeTexts[$key]) { throw "self-test mutation did not apply: $name" }
        $rejected = $false
        try { Assert-CurrentRoute $mutated } catch { $rejected = $true }
        if (-not $rejected) { throw "route validator accepted forbidden mutation: $name" }
    }
    Assert-MutationRejected 'M23-single-route' 'm23' 'Route B after an M22 R3 stop-loss declaration' 'implementation waits for M22 S7 only'
    Assert-MutationRejected 'M22-stalls-excluded' 'route' 'implementation STEP counts' 'implementation STEP does not count'
    Assert-MutationRejected 'M24-reference-only-GO' 'm24' 'gate 2 remains NO-GO/deferred' 'gate 2 remains GO'
    Assert-MutationRejected 'M25-conflated-verdict' 'm25' 'project §13 completion GO/NO-GO' 'complete-with-deferrals'
    Assert-MutationRejected 'M25-converter-gate' 'm25' 'M24 native UI library mechanism is GO' 'M24 native GUI converter is GO'
    Assert-MutationRejected 'M25-converter-not-external' 'm25' 'The GUI format converter is an external' 'The GUI format converter is a required'
    Assert-MutationRejected 'M25-roadmap-converter-gate' 'roadmap' 'GUI 格式转换器已外移为外部项目，非发布门' 'GUI 格式转换器必须 GO 才能发布'
    Assert-MutationRejected 'M25-direction-converter-gate' 'direction' 'M25 v1.0 发布门只依赖语言核心' 'M25 v1.0 发布门依赖外部 GUI 转换器'
    Assert-MutationRejected 'M27-blocks-v1' 'roadmap' '核心语言/Runtime/Host 能力轨（不阻塞 M25 v1.0 发布门）' '核心语言/Runtime/Host 能力轨（阻塞 M25 v1.0 发布门）'
    Assert-MutationRejected 'M28-blocks-v1' 'roadmap' '核心原生 UI 机制演进轨（不阻塞 M25 v1.0 发布门' '核心原生 UI 机制演进轨（阻塞 M25 v1.0 发布门'
    Write-Output 'STEP_0124_NEGATIVE_OK cases=M23-single-route,M22-stalls-excluded,M24-reference-only-GO,M25-conflated-verdict,M25-converter-gate,M25-converter-not-external,M25-roadmap-converter-gate,M25-direction-converter-gate,M27-blocks-v1,M28-blocks-v1'
}

# Historical per-STEP execution logs (`docs/steps/`) were archived on branch
# `archive-v0.0.2-history`; future STEP numbers remain unreserved by the plan invariant above.
Write-Output 'STEP_0124_OK milestones=M14-M28 steps=unreserved layers=language,web-ui,native-automation,external-vision-model,external-applications,production-engineering,platform-breadth-language-v1,compiler-self-host,language-v1-batch-3,native-ui-mechanism,release-v1-completion,external-pdf-document-processing,harness-ai-script-orchestration,native-ui-interaction-motion-controls'

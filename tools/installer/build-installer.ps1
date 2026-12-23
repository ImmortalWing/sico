[CmdletBinding()]
param(
    [string]$SourceRoot = '',
    [string]$OutputDir = '',
    [string]$IsccPath = '',
    [string]$Toolchain = '1.100.0-x86_64-pc-windows-gnu',
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$OutputEncoding = [Text.UTF8Encoding]::new($false)

$repoRoot = (Resolve-Path (Split-Path -Parent (Split-Path -Parent $PSScriptRoot))).Path

function Get-WorkspaceVersion {
    $tomlPath = Join-Path $repoRoot 'Cargo.toml'
    $text = [IO.File]::ReadAllText($tomlPath, [Text.Encoding]::UTF8)
    $sec = [regex]::Match($text, '(?m)^\[workspace\.package\]\s*$')
    if (-not $sec.Success) { throw 'Cargo.toml missing [workspace.package]' }
    $after = $text.Substring($sec.Index + $sec.Length)
    $next = [regex]::Match($after, '(?m)^\[')
    $body = if ($next.Success) { $after.Substring(0, $next.Index) } else { $after }
    $ver = [regex]::Match($body, '(?m)^\s*version\s*=\s*"([^"]+)"\s*$')
    if (-not $ver.Success) { throw 'Cargo.toml [workspace.package] missing version' }
    return $ver.Groups[1].Value
}

function Find-Iscc {
    param([string]$Explicit)
    if (-not [string]::IsNullOrWhiteSpace($Explicit)) {
        if (-not (Test-Path -LiteralPath $Explicit -PathType Leaf)) {
            throw "Explicit -IsccPath not found: $Explicit"
        }
        return (Resolve-Path -LiteralPath $Explicit).Path
    }
    $cmd = Get-Command iscc -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }

    $regRoots = @(
        'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup*',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup*',
        'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup*'
    )
    foreach ($pattern in $regRoots) {
        $items = @(Get-ItemProperty $pattern -ErrorAction SilentlyContinue | Sort-Object DisplayVersion -Descending)
        foreach ($item in $items) {
            if ($item.PSObject.Properties['InstallLocation'] -and $item.InstallLocation) {
                $candidate = Join-Path $item.InstallLocation 'ISCC.exe'
                if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                    return $candidate
                }
            }
        }
    }

    foreach ($drive in @('C:', 'D:', 'E:')) {
        foreach ($rel in @(
            'Program Files\Inno Setup 7\ISCC.exe',
            'Program Files (x86)\Inno Setup 7\ISCC.exe',
            'Program Files\Inno Setup 6\ISCC.exe',
            'Program Files (x86)\Inno Setup 6\ISCC.exe'
        )) {
            $candidate = Join-Path $drive $rel
            if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                return $candidate
            }
        }
    }
    throw 'Inno Setup (ISCC.exe) not found via -IsccPath, PATH, registry, or standard Program Files paths.'
}

function Copy-FilteredDocs {
    param([string]$SourceDir, [string]$DestDir)
    New-Item -ItemType Directory -Force -Path $DestDir | Out-Null
    Copy-Item -Path (Join-Path $SourceDir '*') -Destination $DestDir -Recurse -Force
    Get-ChildItem -LiteralPath $DestDir -Recurse -File -Filter '*.ps1' | Remove-Item -Force
}

$version = Get-WorkspaceVersion
$targetTriple = 'x86_64-pc-windows-gnu'
if ([string]::IsNullOrWhiteSpace($OutputDir)) {
    $OutputDir = Join-Path $repoRoot 'target\installer-out'
}
$resolvedOutDir = [IO.Path]::GetFullPath($OutputDir)
New-Item -ItemType Directory -Force -Path $resolvedOutDir | Out-Null

$iscc = Find-Iscc -Explicit $IsccPath
Write-Host ("==> using ISCC: {0}" -f $iscc)

if ([string]::IsNullOrWhiteSpace($SourceRoot)) {
    $cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
    if (-not (Test-Path -LiteralPath $cargo -PathType Leaf)) {
        $cargo = (Get-Command cargo -ErrorAction Stop).Source
    }
    $env:RUSTUP_TOOLCHAIN = $Toolchain

    if (-not $SkipBuild) {
        Write-Host ("==> building root release tools ({0})" -f $Toolchain)
        & $cargo build --locked --offline --release `
            -p sico-cli `
            -p sico-app-cli `
            -p sico-language-server `
            -p sico-ai-tools `
            -p sico-mcp-server `
            -p sico-registry-server `
            -p sico-desktop-host
        if ($LASTEXITCODE -ne 0) { throw "root release build failed (exit=$LASTEXITCODE)" }

        Write-Host ("==> building sico-runner release ({0})" -f $Toolchain)
        $runnerManifest = Join-Path $repoRoot 'runner\sico-runner\Cargo.toml'
        & $cargo build --locked --offline --release --manifest-path $runnerManifest
        if ($LASTEXITCODE -ne 0) { throw "sico-runner release build failed (exit=$LASTEXITCODE)" }
    }

    $stagingRoot = Join-Path $repoRoot "target\installer-staging\v$version"
    if (Test-Path -LiteralPath $stagingRoot) {
        Remove-Item -LiteralPath $stagingRoot -Recurse -Force
    }
    New-Item -ItemType Directory -Force -Path `
        (Join-Path $stagingRoot 'bin'), `
        (Join-Path $stagingRoot 'runtime'), `
        (Join-Path $stagingRoot 'docs'), `
        (Join-Path $stagingRoot 'ai'), `
        (Join-Path $stagingRoot 'licenses') | Out-Null

    $rootRelease = Join-Path $repoRoot 'target\release'
    $rootBins = @(
        'sico.exe',
        'sico-app.exe',
        'sico-lsp.exe',
        'sico-ai-tool.exe',
        'sico-mcp-server.exe',
        'sico-registry.exe',
        'sico-desktop-host.exe',
        'sico-desktop-launcher.exe'
    )
    foreach ($name in $rootBins) {
        $src = Join-Path $rootRelease $name
        if (-not (Test-Path -LiteralPath $src -PathType Leaf)) {
            throw "Required release binary missing: $src"
        }
        Copy-Item -LiteralPath $src -Destination (Join-Path $stagingRoot "bin\$name")
    }

    $runnerBin = Join-Path $repoRoot 'runner\sico-runner\target\release\sico-runner.exe'
    if (-not (Test-Path -LiteralPath $runnerBin -PathType Leaf)) {
        throw "Required runner release binary missing: $runnerBin"
    }
    Copy-Item -LiteralPath $runnerBin -Destination (Join-Path $stagingRoot 'bin\sico-runner.exe')
    Copy-Item -LiteralPath (Join-Path $repoRoot 'assets\desktop\sico-file.ico') -Destination (Join-Path $stagingRoot 'bin\sico-file.ico')

    $runtimeOut = @(& (Join-Path $repoRoot 'tools\ensure-wasmtime.ps1') -RepositoryRoot $repoRoot)
    $wasmtimeExe = [string]$runtimeOut[-1]
    if (-not (Test-Path -LiteralPath $wasmtimeExe -PathType Leaf)) {
        throw "Wasmtime runtime missing: $wasmtimeExe"
    }
    Copy-Item -LiteralPath $wasmtimeExe -Destination (Join-Path $stagingRoot 'runtime\wasmtime.exe')
    $runtimeLicense = Join-Path (Split-Path -Parent $wasmtimeExe) 'LICENSE'
    if (Test-Path -LiteralPath $runtimeLicense -PathType Leaf) {
        Copy-Item -LiteralPath $runtimeLicense -Destination (Join-Path $stagingRoot 'licenses\WASMTIME-LICENSE')
    }

    Copy-FilteredDocs -SourceDir (Join-Path $repoRoot 'docs\user-guide') -DestDir (Join-Path $stagingRoot 'docs')
    Copy-Item -Path (Join-Path $PSScriptRoot 'ai-kit\*') -Destination (Join-Path $stagingRoot 'ai') -Recurse -Force
    Copy-Item -LiteralPath (Join-Path $repoRoot 'LICENSE') -Destination (Join-Path $stagingRoot 'LICENSE')

    $commit = (& git -C $repoRoot rev-parse --short HEAD).Trim()
    $readme = @(
        "Sico SDK $version ($targetTriple)",
        '',
        'Included tools (in bin\):',
        '  sico.exe, sico-runner.exe, sico-app.exe, sico-lsp.exe,',
        '  sico-ai-tool.exe, sico-mcp-server.exe, sico-registry.exe,',
        '  sico-desktop-host.exe, sico-desktop-launcher.exe',
        '',
        'AI guide & optional Skill: ai\AI-GUIDE.md and ai\skills\sico-language\',
        'Offline user guide: docs\README.md',
        "Commit: $commit",
        'Code signing: unsigned development installer'
    ) -join "`r`n"
    [IO.File]::WriteAllText((Join-Path $stagingRoot 'README.txt'), "$readme`r`n", [Text.UTF8Encoding]::new($false))

    # Offline smoke test of staged SDK (verifies sibling sico-runner discovery without SICO_RUNNER).
    $prevRunner = $env:SICO_RUNNER
    $prevCache = $env:SICO_CACHE_DIR
    $smokeDir = Join-Path $env:TEMP ("sico-installer-smoke-" + $PID)
    New-Item -ItemType Directory -Force -Path $smokeDir | Out-Null
    try {
        Remove-Item Env:SICO_RUNNER -ErrorAction SilentlyContinue
        $env:SICO_CACHE_DIR = Join-Path $smokeDir 'cache'
        $stagedSico = Join-Path $stagingRoot 'bin\sico.exe'
        $verOut = ((& $stagedSico --version) -join "`n").Trim()
        if ($LASTEXITCODE -ne 0 -or $verOut -cne "sico $version") {
            throw "Staged sico --version failed: $verOut"
        }
        $smokeSrc = Join-Path $smokeDir 'add.sico'
        $program = @'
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
  match I64.checked_add(I64.literal(1), I64.literal(2)):
    case ok(sum):
      return ok(ScriptOutput(stdout: sico.text.encode(sico.i64.to_text(sum)), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
    case error(_):
      return error(ScriptError(code: ScriptErrorCode.DomainError, message: "overflow"))
  end match
end function
'@
        [IO.File]::WriteAllText($smokeSrc, $program, [Text.UTF8Encoding]::new($false))
        $runOut = ((@("" | & $stagedSico run $smokeSrc)) -join "`n").Trim()
        if ($LASTEXITCODE -ne 0 -or $runOut -cne '3') {
            throw "Staged sico run sibling-runner smoke failed: exit=$LASTEXITCODE output='$runOut'"
        }
        foreach ($aiFile in @('ai\AI-GUIDE.md', 'ai\skills\sico-language\SKILL.md', 'bin\sico-mcp-server.exe')) {
            if (-not (Test-Path -LiteralPath (Join-Path $stagingRoot $aiFile) -PathType Leaf)) {
                throw "Staged AI kit file missing: $aiFile"
            }
        }
        Write-Host ("STAGED_SDK_SMOKE_OK version={0} sibling_runner=ok ai_kit=ok" -f $verOut)
    }
    finally {
        if ($null -ne $prevRunner) { $env:SICO_RUNNER = $prevRunner }
        else { Remove-Item Env:SICO_RUNNER -ErrorAction SilentlyContinue }
        if ($null -ne $prevCache) { $env:SICO_CACHE_DIR = $prevCache }
        else { Remove-Item Env:SICO_CACHE_DIR -ErrorAction SilentlyContinue }
        if (Test-Path -LiteralPath $smokeDir) { Remove-Item -LiteralPath $smokeDir -Recurse -Force }
    }

    $resolvedSource = $stagingRoot
}
else {
    $resolvedSource = [IO.Path]::GetFullPath($SourceRoot).TrimEnd('\')
    if (-not (Test-Path -LiteralPath $resolvedSource -PathType Container)) {
        throw "SourceRoot does not exist: $resolvedSource"
    }
}

$outputBase = "SicoSetup-$version-$targetTriple"
$issPath = Join-Path $PSScriptRoot 'sico.iss'
& $iscc `
    "/DSourceRoot=$resolvedSource" `
    "/DMyAppVersion=$version" `
    "/DOutputDirPath=$resolvedOutDir" `
    "/DOutputBaseName=$outputBase" `
    $issPath
if ($LASTEXITCODE -ne 0) {
    throw "ISCC.exe failed with exit code $LASTEXITCODE"
}

$outExe = Join-Path $resolvedOutDir "$outputBase.exe"
if (-not (Test-Path -LiteralPath $outExe -PathType Leaf)) {
    throw "Expected installer output not found: $outExe"
}
$info = Get-Item -LiteralPath $outExe
$sha = (Get-FileHash -LiteralPath $outExe -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Host ("SICO_INSTALLER_BUILD_OK output={0} bytes={1} sha256={2}" -f $outExe, $info.Length, $sha)

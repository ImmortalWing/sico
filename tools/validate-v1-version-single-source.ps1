<#
.SYNOPSIS
M25 v1 version single-source guard (source-level; no built binary required).

.DESCRIPTION
Treats Cargo.toml [workspace.package] version as the only authoritative version
source and asserts that every other version-bearing surface is derived from it
rather than duplicating a literal:

  1. the workspace manifest declares exactly one semver version;
  2. sico-cli builds the root `sico` command version from
     env!("CARGO_PKG_VERSION") (no literal version in .version(...));
  3. the two user-guide docs carry the single-source marker on their version
     statement line and never spell out the authoritative version literal;
  4. the installer gate '^sico\s+\S+$' still exists and accepts the version
     string derived from the manifest (checked symbolically, without running
     any possibly stale binary).

Exit code 0 on success, 1 on any assertion failure.
#>
param(
    [string]$RepositoryRoot = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$OutputEncoding = [Text.UTF8Encoding]::new($false)

$root = (Resolve-Path $RepositoryRoot).Path
$marker = 'sico-version-single-source'
$installerGate = '^sico\s+\S+$'

function Read-SourceFile {
    param([Parameter(Mandatory = $true)][string]$RelativePath)

    $path = Join-Path $root $RelativePath
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "missing required source file: $RelativePath"
    }
    return [IO.File]::ReadAllText($path, [Text.Encoding]::UTF8)
}

function Assert-Count {
    param(
        [Parameter(Mandatory = $true)][int]$Actual,
        [Parameter(Mandatory = $true)][int]$Expected,
        [Parameter(Mandatory = $true)][string]$What
    )

    if ($Actual -ne $Expected) {
        throw "$What expected exactly $Expected occurrence(s), found $Actual"
    }
}

try {
    # 1. Authoritative version: Cargo.toml [workspace.package] version.
    $manifest = Read-SourceFile 'Cargo.toml'
    Assert-Count ([regex]::Matches($manifest, '(?m)^\[workspace\.package\]\s*$').Count) 1 'workspace.package section'

    $section = [regex]::Match($manifest, '(?m)^\[workspace\.package\]\s*$')
    $afterSection = $manifest.Substring($section.Index + $section.Length)
    $nextSection = [regex]::Match($afterSection, '(?m)^\[')
    $sectionBody = if ($nextSection.Success) {
        $afterSection.Substring(0, $nextSection.Index)
    } else {
        $afterSection
    }
    $versionLine = [regex]::Match($sectionBody, '(?m)^\s*version\s*=\s*"(?<v>[^"]+)"\s*$')
    if (-not $versionLine.Success) {
        throw 'Cargo.toml [workspace.package] has no version = "..." entry'
    }
    Assert-Count ([regex]::Matches($sectionBody, '(?m)^\s*version\s*=').Count) 1 'workspace.package version entry'

    $version = $versionLine.Groups['v'].Value
    if ($version -notmatch '^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$') {
        throw "workspace version is not a semver literal: '$version'"
    }

    # 2. CLI version source: the root `sico` command must derive from the manifest.
    $cli = Read-SourceFile 'crates/sico-cli/src/lib.rs'
    $derivedVersionCall = 'Command::new\("sico"\)\s*\.version\(\s*env!\("CARGO_PKG_VERSION"\)\s*\)'
    Assert-Count ([regex]::Matches($cli, $derivedVersionCall).Count) 1 'derived sico --version source'
    if ([regex]::IsMatch($cli, 'Command::new\("sico"\)\s*\.version\(\s*"')) {
        throw 'sico-cli hardcodes a literal version in .version(...) instead of env!("CARGO_PKG_VERSION")'
    }

    # 3. Docs: no duplicated current-version literal; point at the single source.
    $docs = @(
        @{
            Path        = 'docs/user-guide/README.md'
            # \u672C\u76EE\u5F55\u63CF\u8FF0 = the README line prefix; \u5F53\u524D...\u6D41\u7A0B = its suffix.
            # Unicode escapes keep this BOM-less script ASCII-only for Windows PowerShell 5.1.
            LinePattern = '(?m)^\u672C\u76EE\u5F55\u63CF\u8FF0 Sico .*\u5F53\u524D\u771F\u5B9E\u53EF\u7528\u7684\u6A21\u5757\u5316\u7528\u6237\u6D41\u7A0B.*$'
        },
        @{
            Path        = 'docs/user-guide/INSTALLATION.md'
            # \u5F53\u524D\u5F00\u53D1\u7EBF = the INSTALLATION.md line prefix.
            LinePattern = '(?m)^\u5F53\u524D\u5F00\u53D1\u7EBF.*$'
        }
    )
    $versionLiteral = '(?<![0-9A-Za-z._-])' + [regex]::Escape($version) + '(?![0-9A-Za-z._-])'

    foreach ($doc in $docs) {
        $text = Read-SourceFile $doc.Path
        Assert-Count ([regex]::Matches($text, [regex]::Escape($marker)).Count) 1 "version marker in $($doc.Path)"

        $statementLines = [regex]::Matches($text, $doc.LinePattern)
        Assert-Count $statementLines.Count 1 "version statement line in $($doc.Path)"
        $statement = $statementLines[0].Value

        if (-not $statement.Contains($marker)) {
            throw "version marker is not on the version statement line in $($doc.Path)"
        }
        if (-not $statement.Contains('Cargo.toml') -or -not $statement.Contains('sico --version')) {
            throw "version statement in $($doc.Path) must name Cargo.toml and sico --version as the authoritative sources"
        }
        if ($statement -match '`\d+\.\d+\.\d+`') {
            throw "version statement in $($doc.Path) hardcodes a current-version literal"
        }
        if ([regex]::IsMatch($text, $versionLiteral)) {
            throw "$($doc.Path) hardcodes the authoritative version '$version'; it must be derived instead"
        }
    }

    # 4. Installer gate: unchanged and still compatible with a derived version string.
    $installer = Read-SourceFile 'tools/install-windows.ps1'
    if (-not $installer.Contains("'$installerGate'")) {
        throw "installer version gate '$installerGate' was changed or removed"
    }
    $derivedVersionOutput = "sico $version"
    if ($derivedVersionOutput -notmatch $installerGate) {
        throw "manifest-derived version output '$derivedVersionOutput' does not satisfy installer gate '$installerGate'"
    }

    Write-Output "V1_VERSION_SINGLE_SOURCE_OK version=$version source=Cargo.toml cli=env!CARGO_PKG_VERSION docs=2 installer_gate=preserved binary=not-required"
    exit 0
} catch {
    [Console]::Error.WriteLine("V1_VERSION_SINGLE_SOURCE_FAIL: $($_.Exception.Message)")
    exit 1
}

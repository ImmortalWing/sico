[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$SdkArchive,

    [Parameter(Mandatory = $true)]
    [string]$Version,

    [Parameter(Mandatory = $true)]
    [string]$OutputPath,

    [Parameter(Mandatory = $true)]
    [string]$WorkDirectory
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Resolve-NativeTool {
    param([Parameter(Mandatory = $true)][string]$Name)
    return (Get-Command $Name -ErrorAction Stop).Source
}

function Assert-SafeDirectory {
    param([Parameter(Mandatory = $true)][string]$Path)

    $fullPath = [IO.Path]::GetFullPath($Path).TrimEnd('\')
    $root = [IO.Path]::GetPathRoot($fullPath).TrimEnd('\')
    if ($fullPath -eq $root -or $fullPath.Length -le ($root.Length + 3)) {
        throw "Unsafe work directory: $fullPath"
    }
    return $fullPath
}

if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$') {
    throw "Version is not canonical SemVer: $Version"
}

$sdkArchivePath = (Resolve-Path -LiteralPath $SdkArchive -ErrorAction Stop).Path
$sdkArchiveName = Split-Path -Leaf $sdkArchivePath
$sourceDirectory = (Split-Path -Parent $sdkArchivePath).TrimEnd('\') + '\'
$outputFile = [IO.Path]::GetFullPath($OutputPath)
$outputDirectory = Split-Path -Parent $outputFile
$workRoot = Assert-SafeDirectory $WorkDirectory

if (-not (Test-Path -LiteralPath $outputDirectory -PathType Container)) {
    throw "Installer output directory does not exist: $outputDirectory"
}
if (Test-Path -LiteralPath $outputFile) {
    throw "Refusing to overwrite installer output: $outputFile"
}
if (Test-Path -LiteralPath $workRoot) {
    throw "Installer work directory already exists: $workRoot"
}
New-Item -ItemType Directory -Path $workRoot | Out-Null

$iexpress = Resolve-NativeTool -Name 'iexpress.exe'
$powershell = Resolve-NativeTool -Name 'powershell.exe'
$tag = "v$Version"
$bootstrapPath = Join-Path $sourceDirectory 'sico-setup-bootstrap.ps1'
$bootstrapTemplate = Join-Path $PSScriptRoot 'windows-installer-bootstrap.ps1'
$sedPath = Join-Path $workRoot 'sico-setup.sed'
$validationInstall = Join-Path $workRoot 'installed-sdk'
$originalUserPath = [Environment]::GetEnvironmentVariable('Path', [EnvironmentVariableTarget]::User)
$previousNoUi = $env:SICO_SETUP_NO_UI
$previousInstallDir = $env:SICO_SETUP_INSTALL_DIR
$completed = $false

try {
    if (Test-Path -LiteralPath $bootstrapPath) {
        throw "Temporary bootstrap path already exists: $bootstrapPath"
    }

    Copy-Item -LiteralPath $bootstrapTemplate -Destination $bootstrapPath
    # Pin source file timestamps to the ZIP/DOS epoch (matching
    # release-windows.ps1 New-DeterministicZip) so IExpress embeds stable CAB
    # file dates across independent builds.
    $fixedUtc = [DateTime]::SpecifyKind([DateTime]::new(1980, 1, 1, 0, 0, 0), [DateTimeKind]::Utc)
    [IO.File]::SetLastWriteTimeUtc($bootstrapPath, $fixedUtc)
    [IO.File]::SetLastWriteTimeUtc($sdkArchivePath, $fixedUtc)

    $sed = @"
[Version]
Class=IEXPRESS
SEDVersion=3

[Options]
PackagePurpose=InstallApp
ShowInstallProgramWindow=0
HideExtractAnimation=1
UseLongFileName=1
InsideCompressed=0
CAB_FixedSize=0
CAB_ResvCodeSigning=0
RebootMode=N
InstallPrompt=%InstallPrompt%
DisplayLicense=%DisplayLicense%
FinishMessage=%FinishMessage%
TargetName=%TargetName%
FriendlyName=%FriendlyName%
AppLaunched=%AppLaunched%
PostInstallCmd=<None>
AdminQuietInstCmd=
UserQuietInstCmd=
SourceFiles=SourceFiles

[Strings]
InstallPrompt=
DisplayLicense=
FinishMessage=
TargetName=$outputFile
FriendlyName=Sico $tag Installer
AppLaunched=powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File sico-setup-bootstrap.ps1 -Archive $sdkArchiveName
FILE0=sico-setup-bootstrap.ps1
FILE1=$sdkArchiveName

[SourceFiles]
SourceFiles0=$sourceDirectory

[SourceFiles0]
%FILE0%=
%FILE1%=
"@
    [IO.File]::WriteAllText($sedPath, $sed, [Text.Encoding]::ASCII)

    Write-Host '==> create self-contained Windows installer'
    $iexpressProc = Start-Process -FilePath $iexpress -ArgumentList @('/N', '/Q', $sedPath) -Wait -PassThru -WindowStyle Hidden
    if ($iexpressProc.ExitCode -ne 0) {
        throw "IExpress failed with exit code $($iexpressProc.ExitCode)"
    }

    # IExpress returns before its cabinet worker finishes merging RCX*.tmp into
    # the wextract stub. Wait until the installer exceeds the SDK archive size,
    # no RCX*.tmp staging file remains, and the output opens exclusively.
    $minInstallerBytes = (Get-Item -LiteralPath $sdkArchivePath).Length
    $deadline = [DateTimeOffset]::UtcNow.AddMinutes(3)
    $ready = $false
    while (-not $ready -and [DateTimeOffset]::UtcNow -lt $deadline) {
        $pendingTmp = @(Get-ChildItem -LiteralPath $outputDirectory -Filter 'RCX*.tmp' -File -ErrorAction SilentlyContinue)
        if ($pendingTmp.Count -eq 0 -and (Test-Path -LiteralPath $outputFile -PathType Leaf)) {
            if ((Get-Item -LiteralPath $outputFile).Length -gt $minInstallerBytes) {
                try {
                    $stream = [IO.File]::Open(
                        $outputFile,
                        [IO.FileMode]::Open,
                        [IO.FileAccess]::Read,
                        [IO.FileShare]::None
                    )
                    $stream.Dispose()
                    $ready = $true
                    continue
                } catch [IO.IOException] {}
            }
        }
        Start-Sleep -Milliseconds 250
    }
    if (-not $ready) {
        throw "Windows installer was not finalized or remained locked: $outputFile"
    }

    if (-not ([System.Management.Automation.PSTypeName]'SicoDeterministicPeNormalizer').Type) {
        Add-Type -Language CSharp -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.IO;

public static class SicoDeterministicPeNormalizer {
    private const uint MaxDepth = 8;
    private const uint MaxDirs = 4096;

    public static string NormalizeInstallerPe(string path) {
        byte[] data = File.ReadAllBytes(path);
        if (data.Length < 0x40 || data[0] != (byte)'M' || data[1] != (byte)'Z') {
            throw new InvalidDataException("Invalid MZ header in installer PE: " + path);
        }
        int peOff = BitConverter.ToInt32(data, 0x3C);
        if (peOff < 0 || peOff + 24 > data.Length ||
            data[peOff] != (byte)'P' || data[peOff + 1] != (byte)'E' ||
            data[peOff + 2] != 0 || data[peOff + 3] != 0) {
            throw new InvalidDataException("Invalid PE signature in installer PE: " + path);
        }
        int numSections = BitConverter.ToUInt16(data, peOff + 6);
        int optSize = BitConverter.ToUInt16(data, peOff + 20);
        int optOff = peOff + 24;
        if (optSize < 68 || optOff + optSize > data.Length) {
            throw new InvalidDataException("Truncated PE optional header in installer PE");
        }
        ushort magic = BitConverter.ToUInt16(data, optOff);
        int dataDirBase;
        int numRvaOff;
        if (magic == 0x010B) {
            numRvaOff = optOff + 92;
            dataDirBase = optOff + 96;
        } else if (magic == 0x020B) {
            numRvaOff = optOff + 108;
            dataDirBase = optOff + 112;
        } else {
            throw new InvalidDataException("Unsupported PE optional header magic: 0x" + magic.ToString("X4"));
        }
        if (numRvaOff + 4 > optOff + optSize) {
            throw new InvalidDataException("PE optional header missing NumberOfRvaAndSizes");
        }
        uint numRva = BitConverter.ToUInt32(data, numRvaOff);
        int rsrcDirEntryOff = dataDirBase + (2 * 8);
        if (numRva <= 2 || rsrcDirEntryOff + 8 > optOff + optSize) {
            throw new InvalidDataException("PE optional header missing resource data directory");
        }
        uint rsrcRva = BitConverter.ToUInt32(data, rsrcDirEntryOff);
        uint rsrcDirSize = BitConverter.ToUInt32(data, rsrcDirEntryOff + 4);
        if (rsrcRva == 0 || rsrcDirSize < 16) {
            throw new InvalidDataException("Installer PE has no valid resource directory");
        }

        int secTableOff = optOff + optSize;
        if (secTableOff + numSections * 40 > data.Length) {
            throw new InvalidDataException("Truncated PE section table");
        }
        int rsrcSecRawPtr = -1;
        uint rsrcSecVa = 0;
        uint rsrcSecRawSize = 0;
        for (int i = 0; i < numSections; i++) {
            int o = secTableOff + i * 40;
            uint virtSize = BitConverter.ToUInt32(data, o + 8);
            uint virtAddr = BitConverter.ToUInt32(data, o + 12);
            uint rawSize = BitConverter.ToUInt32(data, o + 16);
            uint rawPtr = BitConverter.ToUInt32(data, o + 20);
            uint span = Math.Max(virtSize, rawSize);
            if (rsrcRva >= virtAddr && rsrcRva < virtAddr + span) {
                rsrcSecRawPtr = (int)rawPtr;
                rsrcSecVa = virtAddr;
                rsrcSecRawSize = rawSize;
                break;
            }
        }
        if (rsrcSecRawPtr < 0 || (long)rsrcSecRawPtr + rsrcSecRawSize > data.Length) {
            throw new InvalidDataException("Could not locate valid .rsrc section for RVA 0x" + rsrcRva.ToString("X"));
        }
        long rsrcDelta = (long)rsrcRva - (long)rsrcSecVa;
        long rsrcBaseOff = (long)rsrcSecRawPtr + rsrcDelta;
        long rsrcEndOff = (long)rsrcSecRawPtr + rsrcSecRawSize;
        if (rsrcBaseOff < 0 || rsrcBaseOff + 16 > rsrcEndOff) {
            throw new InvalidDataException("Resource directory base out of section bounds");
        }

        var visited = new HashSet<uint>();
        int normalizedCount = NormalizeResourceDir(data, rsrcBaseOff, rsrcEndOff, 0, 0, visited);
        if (normalizedCount <= 0) {
            throw new InvalidDataException("No IMAGE_RESOURCE_DIRECTORY nodes normalized");
        }

        int checksumOff = optOff + 64;
        uint checksum = ComputePeCheckSum(data, checksumOff);
        byte[] csBytes = BitConverter.GetBytes(checksum);
        Buffer.BlockCopy(csBytes, 0, data, checksumOff, 4);

        File.WriteAllBytes(path, data);
        return string.Format("rsrc_dirs={0} checksum=0x{1:X8}", normalizedCount, checksum);
    }

    private static int NormalizeResourceDir(
        byte[] data,
        long rsrcBaseOff,
        long rsrcEndOff,
        uint relOff,
        uint depth,
        HashSet<uint> visited
    ) {
        if (depth > MaxDepth) {
            throw new InvalidDataException("PE resource directory depth exceeded limit " + MaxDepth);
        }
        if (!visited.Add(relOff)) {
            return 0;
        }
        if (visited.Count > MaxDirs) {
            throw new InvalidDataException("PE resource directory count exceeded limit " + MaxDirs);
        }
        long absOff = rsrcBaseOff + relOff;
        if (absOff < rsrcBaseOff || absOff + 16 > rsrcEndOff) {
            throw new InvalidDataException("PE resource directory header out of bounds at +0x" + relOff.ToString("X"));
        }
        // Clear IMAGE_RESOURCE_DIRECTORY.TimeDateStamp (4 bytes at +4).
        data[absOff + 4] = 0;
        data[absOff + 5] = 0;
        data[absOff + 6] = 0;
        data[absOff + 7] = 0;
        int count = 1;

        int numNamed = BitConverter.ToUInt16(data, (int)(absOff + 12));
        int numId = BitConverter.ToUInt16(data, (int)(absOff + 14));
        int total = numNamed + numId;
        long entriesStart = absOff + 16;
        long entriesEnd = entriesStart + (long)total * 8L;
        if (entriesEnd > rsrcEndOff) {
            throw new InvalidDataException("PE resource directory entries out of bounds at +0x" + relOff.ToString("X"));
        }
        for (int i = 0; i < total; i++) {
            long entryOff = entriesStart + (long)i * 8L;
            uint offsetToData = BitConverter.ToUInt32(data, (int)(entryOff + 4));
            if ((offsetToData & 0x80000000u) != 0u) {
                uint childRel = offsetToData & 0x7FFFFFFFu;
                count += NormalizeResourceDir(data, rsrcBaseOff, rsrcEndOff, childRel, depth + 1, visited);
            }
        }
        return count;
    }

    private static uint ComputePeCheckSum(byte[] data, int checksumOff) {
        ulong sum = 0;
        int len = data.Length;
        for (int i = 0; i < len; i += 2) {
            if (i == checksumOff || i == checksumOff + 2) {
                continue;
            }
            uint w = (i + 1 < len)
                ? ((uint)data[i] | ((uint)data[i + 1] << 8))
                : (uint)data[i];
            sum += w;
            sum = (sum & 0xFFFFu) + (sum >> 16);
        }
        sum = (sum & 0xFFFFu) + (sum >> 16);
        return (uint)((sum & 0xFFFFu) + (ulong)len);
    }
}
'@
    }
    $normSummary = [SicoDeterministicPeNormalizer]::NormalizeInstallerPe($outputFile)
    Write-Host "==> normalized deterministic PE installer metadata ($normSummary)"

    function Invoke-BoundedInstaller {
        param(
            [Parameter(Mandatory = $true)][string]$FilePath,
            [Parameter(Mandatory = $true)][string]$Label,
            [int]$TimeoutMs = 180000
        )
        $proc = Start-Process -FilePath $FilePath -PassThru -WindowStyle Hidden
        $null = $proc.Handle # ensure ExitCode is populated on PowerShell 5.1
        if (-not $proc.WaitForExit($TimeoutMs)) {
            Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
            throw "Windows installer $Label timed out after $([int]($TimeoutMs / 1000))s"
        }
        if ($proc.ExitCode -ne 0) {
            throw "Windows installer $Label failed with exit code $($proc.ExitCode)"
        }
    }

    $env:SICO_SETUP_NO_UI = '1'
    $env:SICO_SETUP_INSTALL_DIR = $validationInstall
    Write-Host '==> validate self-contained Windows installer'
    Invoke-BoundedInstaller -FilePath $outputFile -Label 'initial install'
    Write-Host '==> validate Windows installer upgrade over existing installation'
    Invoke-BoundedInstaller -FilePath $outputFile -Label 'upgrade'
    $installedVersion = ((& (Join-Path $validationInstall 'bin/sico.exe') --version) -join "`n").Trim()
    if ($LASTEXITCODE -ne 0 -or $installedVersion -cne "sico $Version") {
        throw "Windows installer version check failed: $installedVersion"
    }

    Write-Host '==> validate Windows installer uninstall'
    & $powershell -NoProfile -ExecutionPolicy Bypass -File `
        (Join-Path $validationInstall 'install-windows.ps1') `
        -Action Uninstall -InstallDirectory $validationInstall
    if ($LASTEXITCODE -ne 0) {
        throw "Windows installer uninstall failed with exit code $LASTEXITCODE"
    }
    if (Test-Path -LiteralPath $validationInstall) {
        throw "Windows installer uninstall left files behind: $validationInstall"
    }

    $completed = $true
    Write-Host "WINDOWS_INSTALLER_OK version=$Version output=$outputFile"
} finally {
    $env:SICO_SETUP_NO_UI = $previousNoUi
    $env:SICO_SETUP_INSTALL_DIR = $previousInstallDir
    [Environment]::SetEnvironmentVariable('Path', $originalUserPath, [EnvironmentVariableTarget]::User)
    Remove-Item -LiteralPath $bootstrapPath -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $validationInstall) {
        Remove-Item -LiteralPath $validationInstall -Recurse -Force
    }
    if (-not $completed -and (Test-Path -LiteralPath $outputFile)) {
        Remove-Item -LiteralPath $outputFile -Force
    }
}

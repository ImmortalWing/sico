; Inno Setup 7 script for the Sico Windows Desktop & AI Developer SDK.
; Build with: powershell -File tools\installer\build-installer.ps1

#ifndef MyAppName
  #define MyAppName "Sico"
#endif
#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif
#ifndef MyAppPublisher
  #define MyAppPublisher "Sico"
#endif
#ifndef MyAppExeName
  #define MyAppExeName "sico-desktop-launcher.exe"
#endif
#ifndef SourceRoot
  #define SourceRoot "..\..\target\installer-staging\v0.1.0"
#endif
#ifndef OutputDirPath
  #define OutputDirPath "..\..\target\installer-out"
#endif
#ifndef OutputBaseName
  #define OutputBaseName "SicoSetup-" + MyAppVersion + "-x86_64-pc-windows-gnu"
#endif

[Setup]
AppId={{8F9E5A3C-6E2D-4B18-9A1D-5C7E0B4A2101}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppComments=Sico 编程语言、原生 Direct2D UI 运行时、MCP 工具与 AI 开发指南
DefaultDirName={autopf}\Sico
DefaultGroupName={#MyAppName}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
WizardStyle=modern
OutputDir={#OutputDirPath}
OutputBaseFilename={#OutputBaseName}
Compression=lzma2
SolidCompression=yes
ChangesAssociations=yes
ChangesEnvironment=yes
SetupIconFile=..\..\assets\desktop\sico-file.ico
UninstallDisplayIcon={app}\bin\sico-file.ico

[Languages]
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "addpath"; Description: "将 Sico 工具链目录 ({app}\bin) 添加到 PATH 环境变量"; GroupDescription: "系统与编辑器集成："
Name: "associate"; Description: "关联 .sico 与 .sapp 文件图标及双击启动"; GroupDescription: "系统与编辑器集成："
Name: "skills\agents"; Description: "安装到通用 Agent 目录 (~/.agents/skills/sico-language，Codex 等)"; GroupDescription: "AI 助手 Sico Skills（可选，卸载时自动清理）："
Name: "skills\antigravity"; Description: "安装到 Antigravity 全局目录 (~/.gemini/config/skills/sico-language)"; GroupDescription: "AI 助手 Sico Skills（可选，卸载时自动清理）："
Name: "skills\claude"; Description: "安装到 Claude Code 全局目录 (~/.claude/skills/sico-language)"; GroupDescription: "AI 助手 Sico Skills（可选，卸载时自动清理）："; Flags: unchecked
Name: "skills\cursor"; Description: "安装到 Cursor 全局目录 (~/.cursor/skills/sico-language)"; GroupDescription: "AI 助手 Sico Skills（可选，卸载时自动清理）："; Flags: unchecked

[Files]
Source: "{#SourceRoot}\bin\*"; DestDir: "{app}\bin"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\runtime\*"; DestDir: "{app}\runtime"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\docs\*"; DestDir: "{app}\docs"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\ai\*"; DestDir: "{app}\ai"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\README.txt"; DestDir: "{app}"; Flags: ignoreversion

; Optional AI Skills installed only when selected by the user in [Tasks]
Source: "{#SourceRoot}\ai\skills\sico-language\*"; DestDir: "{%USERPROFILE}\.agents\skills\sico-language"; Tasks: skills\agents; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\ai\skills\sico-language\*"; DestDir: "{%USERPROFILE}\.gemini\config\skills\sico-language"; Tasks: skills\antigravity; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\ai\skills\sico-language\*"; DestDir: "{%USERPROFILE}\.claude\skills\sico-language"; Tasks: skills\claude; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\ai\skills\sico-language\*"; DestDir: "{%USERPROFILE}\.cursor\skills\sico-language"; Tasks: skills\cursor; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\Sico AI 开发指南"; Filename: "{app}\ai\AI-GUIDE.md"
Name: "{group}\Sico SDK 目录"; Filename: "{app}"
Name: "{group}\卸载 Sico"; Filename: "{uninstallexe}"

[Registry]
Root: HKA; Subkey: "Software\Classes\.sapp\OpenWithProgids"; ValueType: string; ValueName: "Sico.Sapp"; ValueData: ""; Tasks: associate; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Sico.Sapp"; ValueType: string; ValueName: ""; ValueData: "Sico Application Package"; Tasks: associate; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Sico.Sapp\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\bin\sico-file.ico"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Sico.Sapp\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\bin\{#MyAppExeName}"" open ""%1"""; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Applications\{#MyAppExeName}\SupportedTypes"; ValueType: string; ValueName: ".sapp"; ValueData: ""; Tasks: associate; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\.sico"; ValueType: string; ValueName: ""; ValueData: "Sico.Source"; Tasks: associate; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Sico.Source"; ValueType: string; ValueName: ""; ValueData: "Sico Source File"; Tasks: associate; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Sico.Source\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\bin\sico-file.ico"; Tasks: associate

[Run]
Filename: "{app}\bin\sico-desktop-host.exe"; Parameters: "association-apply --executable ""{app}\bin\{#MyAppExeName}"""; Tasks: associate; Flags: runhidden waituntilterminated

[UninstallRun]
Filename: "{app}\bin\sico-desktop-host.exe"; Parameters: "association-remove"; Tasks: associate; Flags: runhidden waituntilterminated; RunOnceId: "SicoAssocRemove"

[Code]
const
  UserEnvKey = 'Environment';
  MachineEnvKey = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';

function EnvRootKey: Integer;
begin
  if IsAdminInstallMode then
    Result := HKEY_LOCAL_MACHINE
  else
    Result := HKEY_CURRENT_USER;
end;

function EnvSubKey: string;
begin
  if IsAdminInstallMode then
    Result := MachineEnvKey
  else
    Result := UserEnvKey;
end;

function TrimTrailingSlash(const S: string): string;
begin
  Result := S;
  while (Length(Result) > 1) and ((Result[Length(Result)] = '\') or (Result[Length(Result)] = '/')) do
    Delete(Result, Length(Result), 1);
end;

function RemovePathEntry(const PathValue, TargetDir: string): string;
var
  Remaining, Part, NormTarget: string;
  SemiPos: Integer;
begin
  Result := '';
  NormTarget := Lowercase(TrimTrailingSlash(TargetDir));
  Remaining := PathValue;
  while Length(Remaining) > 0 do
  begin
    SemiPos := Pos(';', Remaining);
    if SemiPos > 0 then
    begin
      Part := Copy(Remaining, 1, SemiPos - 1);
      Delete(Remaining, 1, SemiPos);
    end
    else
    begin
      Part := Remaining;
      Remaining := '';
    end;
    if (Length(Trim(Part)) > 0) and (Lowercase(TrimTrailingSlash(Trim(Part))) <> NormTarget) then
    begin
      if Length(Result) > 0 then
        Result := Result + ';';
      Result := Result + Part;
    end;
  end;
end;

procedure AddDirToPath(const DirPath: string);
var
  Existing, Cleaned, Updated: string;
begin
  Existing := '';
  RegQueryStringValue(EnvRootKey, EnvSubKey, 'Path', Existing);
  Cleaned := RemovePathEntry(Existing, DirPath);
  if Length(Cleaned) > 0 then
    Updated := Cleaned + ';' + DirPath
  else
    Updated := DirPath;
  RegWriteExpandStringValue(EnvRootKey, EnvSubKey, 'Path', Updated);
end;

procedure RemoveDirFromPath(const DirPath: string);
var
  Existing, Updated: string;
begin
  if RegQueryStringValue(EnvRootKey, EnvSubKey, 'Path', Existing) then
  begin
    Updated := RemovePathEntry(Existing, DirPath);
    if Updated <> Existing then
      RegWriteExpandStringValue(EnvRootKey, EnvSubKey, 'Path', Updated);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addpath') then
    AddDirToPath(ExpandConstant('{app}\bin'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveDirFromPath(ExpandConstant('{app}\bin'));
end;
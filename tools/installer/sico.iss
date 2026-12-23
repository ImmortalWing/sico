; Inno Setup script for the Sico Windows Desktop SDK.
; Build with tools/installer/build-installer.ps1 when Inno Setup (ISCC.exe) is installed.

#define MyAppName "Sico"
#define MyAppVersion "0.1.0"
#define MyAppPublisher "Sico"
#define MyAppExeName "sico-desktop-launcher.exe"

[Setup]
AppId={{8F9E5A3C-6E2D-4B18-9A1D-5C7E0B4A2101}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\Sico
DefaultGroupName={#MyAppName}
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=out
OutputBaseFilename=SicoSetup-{#MyAppVersion}
Compression=lzma
SolidCompression=yes
ChangesAssociations=yes
SetupIconFile=..\..\assets\desktop\sico-file.ico
UninstallDisplayIcon={app}\bin\sico-file.ico

[Files]
Source: "{#SourceRoot}\bin\*"; DestDir: "{app}\bin"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\runtime\*"; DestDir: "{app}\runtime"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\assets\desktop\sico-file.ico"; DestDir: "{app}\bin"; Flags: ignoreversion
Source: "{#SourceRoot}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Registry]
Root: HKCU; Subkey: "Software\Classes\.sapp\OpenWithProgids"; ValueType: string; ValueName: "Sico.Sapp"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\Sico.Sapp"; ValueType: string; ValueName: ""; ValueData: "Sico Application Package"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Sico.Sapp\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\bin\sico-file.ico"
Root: HKCU; Subkey: "Software\Classes\Sico.Sapp\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\bin\{#MyAppExeName}"" open ""%1"""
Root: HKCU; Subkey: "Software\Classes\Applications\{#MyAppExeName}\SupportedTypes"; ValueType: string; ValueName: ".sapp"; ValueData: ""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\.sico"; ValueType: string; ValueName: ""; ValueData: "Sico.Source"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\Sico.Source"; ValueType: string; ValueName: ""; ValueData: "Sico Source File"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Sico.Source\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\bin\sico-file.ico"

[Run]
Filename: "{app}\bin\sico-desktop-host.exe"; Parameters: "association-apply --executable ""{app}\bin\{#MyAppExeName}"""; Flags: runhidden waituntilterminated

[UninstallRun]
Filename: "{app}\bin\sico-desktop-host.exe"; Parameters: "association-remove"; Flags: runhidden waituntilterminated

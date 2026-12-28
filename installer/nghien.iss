#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

; Vietnamese.isl is unofficial: not bundled with Inno Setup. Use it only if it is installed.
#define HaveVietnamese FileExists(CompilerPath + "Languages\Vietnamese.isl")

[Setup]
; Fixed AppId: a later install overwrites the earlier one. Never change this GUID.
AppId={{9D7E5C84-FDBE-466F-BD63-05A97C77D870}
AppName=Tứ Bảo Nghiên
AppVersion={#AppVersion}
AppPublisher=duchuynguyen93
DefaultDirName={autopf}\TuBaoNghien
DisableProgramGroupPage=yes
; Per user, no administrator rights.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\tubao-nghien.exe
SetupIconFile=..\crates\tubao-nghien-app\assets\icon\icon.ico
OutputDir=..\dist
OutputBaseFilename=TuBaoNghien-{#AppVersion}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
#if HaveVietnamese
Name: "vietnamese"; MessagesFile: "compiler:Languages\Vietnamese.isl"
#endif

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\tubao-nghien.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\tubao-nghien-mcp.exe"; DestDir: "{app}"; Flags: ignoreversion
; The same files as scripts/collect-licenses.sh.
Source: "..\vendor\gridcraft\LICENSE-MIT"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\vendor\gridcraft\LICENSE-APACHE"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\vendor\gridcraft\NOTICE"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\vendor\gridcraft\ATTRIBUTION.md"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\packaging\LICENSE-LUCIDE.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Tứ Bảo Nghiên"; Filename: "{app}\tubao-nghien.exe"
Name: "{autodesktop}\Tứ Bảo Nghiên"; Filename: "{app}\tubao-nghien.exe"; Tasks: desktopicon

[Registry]
; "Open with" for the three kinds of file, per user. Their default apps are left alone: only our own
; value is added under each extension, and the keys we own are removed whole at uninstall.
Root: HKCU; Subkey: "Software\Classes\TuBaoNghien.xlsx"; ValueType: string; ValueName: ""; ValueData: "Sổ Excel"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\TuBaoNghien.xlsx\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\tubao-nghien.exe,0"
Root: HKCU; Subkey: "Software\Classes\TuBaoNghien.xlsx\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\tubao-nghien.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\.xlsx"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.xlsx\OpenWithProgids"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.xlsx\OpenWithProgids"; ValueType: string; ValueName: "TuBaoNghien.xlsx"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\TuBaoNghien.xlsm"; ValueType: string; ValueName: ""; ValueData: "Sổ Excel có macro"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\TuBaoNghien.xlsm\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\tubao-nghien.exe,0"
Root: HKCU; Subkey: "Software\Classes\TuBaoNghien.xlsm\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\tubao-nghien.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\.xlsm"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.xlsm\OpenWithProgids"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.xlsm\OpenWithProgids"; ValueType: string; ValueName: "TuBaoNghien.xlsm"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\TuBaoNghien.csv"; ValueType: string; ValueName: ""; ValueData: "Bảng CSV"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\TuBaoNghien.csv\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\tubao-nghien.exe,0"
Root: HKCU; Subkey: "Software\Classes\TuBaoNghien.csv\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\tubao-nghien.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\.csv"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.csv\OpenWithProgids"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.csv\OpenWithProgids"; ValueType: string; ValueName: "TuBaoNghien.csv"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\Applications\tubao-nghien.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Tứ Bảo Nghiên"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Applications\tubao-nghien.exe\SupportedTypes"; ValueType: string; ValueName: ".xlsx"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\tubao-nghien.exe\SupportedTypes"; ValueType: string; ValueName: ".xlsm"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\tubao-nghien.exe\SupportedTypes"; ValueType: string; ValueName: ".csv"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\tubao-nghien.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\tubao-nghien.exe"" ""%1"""

[Run]
Filename: "{app}\tubao-nghien.exe"; Description: "{cm:LaunchProgram,Tứ Bảo Nghiên}"; Flags: nowait postinstall skipifsilent

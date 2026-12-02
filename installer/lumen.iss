; Lumen installer (Inno Setup 6).
; Build:  .\build.ps1 -Release   then   ISCC installer\lumen.iss
; Output: installer\Output\Lumen-Setup-<version>.exe
;
; Installs per user (no admin prompt) into %LOCALAPPDATA%\Programs\Lumen,
; adds Start menu (and optional desktop) shortcuts and an uninstaller.
; Settings, watch history and caches live in %APPDATA% / %LOCALAPPDATA%\lumen and are kept on uninstall.

#define AppName "Lumen"
#define AppVersion "0.1.0"
#define AppExe "lumen.exe"

[Setup]
AppId={{2D9A7E41-5C3B-4F8E-A1D6-7B4E2C9F0A35}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Lumen
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=Output
OutputBaseFilename=Lumen-Setup-{#AppVersion}
SetupIconFile=..\assets\lumen.ico
UninstallDisplayIcon={app}\{#AppExe}
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern
CloseApplications=force
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Shortcuts:"

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\installer\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{userdesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "Start {#AppName}"; Flags: nowait postinstall skipifsilent
; updates run silently: start Lumen again when they finish
Filename: "{app}\{#AppExe}"; Flags: nowait; Check: WizardSilent

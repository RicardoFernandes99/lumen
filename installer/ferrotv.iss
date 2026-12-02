; FerroTV installer (Inno Setup 6).
; Build:  .\build.ps1 -Release   then   ISCC installer\ferrotv.iss
; Output: installer\Output\FerroTV-Setup-<version>.exe
;
; Installs per user (no admin prompt) into %LOCALAPPDATA%\Programs\FerroTV,
; adds Start menu (and optional desktop) shortcuts and an uninstaller.
; Settings, watch history and caches live in %APPDATA% / %LOCALAPPDATA%\ferrotv and are kept on uninstall.

#define AppName "FerroTV"
#define AppVersion "0.1.0"
#define AppExe "ferrotv.exe"

[Setup]
AppId={{6B3C1F2E-8F2A-4C7D-9E51-FE770A1F7C11}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=FerroTV
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=Output
OutputBaseFilename=FerroTV-Setup-{#AppVersion}
SetupIconFile=..\assets\ferrotv.ico
UninstallDisplayIcon={app}\{#AppExe}
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern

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

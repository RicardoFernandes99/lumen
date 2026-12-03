; Lumen installer (Inno Setup 6).
; Build:  .\build.ps1 -Release   then   ISCC installer\lumen.iss
; Output: installer\Output\Lumen-Setup-<version>.exe
;
; Installs per user (no admin prompt) into %LOCALAPPDATA%\Programs\Lumen,
; adds Start menu (and optional desktop) shortcuts and an uninstaller.
; Settings, watch history and caches live in %APPDATA% / %LOCALAPPDATA%\lumen and are kept on uninstall.

#define AppName "Lumen"
#define AppVersion "0.1.8"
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
; Lumen is closed by the [Code] below: Windows' own "close applications" waited on a frozen Lumen
CloseApplications=no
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

[Code]
// Close any running Lumen before files are replaced: ask it to close, give it a moment, then end it.
// (An update hides Lumen and quits it before the installer starts, so normally there is nothing left.)
procedure CloseLumen();
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM {#AppExe}', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(1500);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#AppExe}', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(300);
end;

// A Lumen that is stuck while closing (0.1.5's update froze it inside the graphics driver) can't be
// ended, and keeps its files locked. Windows still lets in-use files be renamed: move them aside so
// the new ones can be copied in. The .old files are removed by the next install (or after a reboot).
procedure MoveAside(const Name: String);
var
  Path: String;
begin
  Path := ExpandConstant('{app}\' + Name);
  DeleteFile(Path + '.old');
  if FileExists(Path) and not DeleteFile(Path) then
    RenameFile(Path, Path + '.old');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  CloseLumen();
  MoveAside('{#AppExe}');
  MoveAside('libmpv-2.dll');
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  CloseLumen();
  Result := True;
end;

[UninstallDelete]
Type: files; Name: "{app}\*.old"

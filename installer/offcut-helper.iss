; Offcut Helper's setup program (plan H13, D-2): Inno Setup 6.
;
; Per user, no admin prompt. It registers the start link, closes a running
; helper before it replaces the files (never during a download), starts the
; helper when it is done, and its uninstaller leaves nothing behind.
;
; Built by tools/make-setup.sh, which passes:
;   /DAppVersion=<the helper's version>
;   /DBundleDir=<the folder tools/make-bundle.sh made: ...\Offcut Helper>
;   /DOutputName=<the setup file's name, without .exe>

#ifndef AppVersion
  #error AppVersion is not set: build with tools/make-setup.sh
#endif
#ifndef BundleDir
  #error BundleDir is not set: build with tools/make-setup.sh
#endif
#ifndef OutputName
  #define OutputName "OffcutHelperSetup"
#endif

#define AppName "Offcut Helper"
#define AppExe "offcut-helper.exe"
; The helper's own folder for jobs, caches and logs (Engine::default_data_dir).
#define DataDir "{localappdata}\OffcutHelper"

[Setup]
; Never change this identity: Windows knows the installed helper by it.
AppId={{1DAFEA6C-F422-4C80-890A-2B7C9175397E}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Offcut
AppPublisherURL=https://offcut-one.vercel.app
VersionInfoVersion={#AppVersion}
VersionInfoCompany=Offcut
VersionInfoDescription={#AppName} Setup
VersionInfoProductName={#AppName}

; This user only: no admin prompt, files under the user's own folder.
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#AppName}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0

; One click: no folder page, no Start-menu page, no "ready" page.
DisableWelcomePage=yes
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
WizardStyle=modern
SetupIconFile=..\crates\helper-app\assets\offcut-helper.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}

; The helper is closed by its own switch (see [Code]), not by Windows'
; restart manager, so a download is never cut off by an upgrade.
CloseApplications=no
RestartApplications=no

Compression=lzma2/max
SolidCompression=yes
OutputBaseFilename={#OutputName}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Messages]
FinishedHeadingLabel=Offcut Helper is installed
FinishedLabelNoIcons=Go back to the Offcut page in your browser. It finds Offcut Helper by itself.
ClickFinish=Click Finish to close this window.

[Files]
Source: "{#BundleDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"

[Registry]
; The start link, offcut-helper://start: the same keys as the helper's
; developer switch (registry.rs). The helper never registers at start.
Root: HKCU; Subkey: "Software\Classes\offcut-helper"; ValueType: string; ValueName: ""; ValueData: "URL:Offcut Helper"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\offcut-helper"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\offcut-helper\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""

[Run]
; Started straight away, so the page that is waiting finds it without one
; more click. It quits by itself after ten idle minutes.
Filename: "{app}\{#AppExe}"; Flags: nowait runasoriginaluser

[UninstallDelete]
; The helper's own folder (jobs, caches, logs, update files) and anything an
; update put beside the program.
Type: filesandordirs; Name: "{#DataDir}"
Type: filesandordirs; Name: "{app}"

[Code]
const
  // offcut-helper.exe --quit-if-idle (control.rs): the running copy is busy.
  EXIT_BUSY = 3;

// Before any file is replaced: ask a running helper to quit. It refuses
// during a download, and then nothing is changed.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Exe: String;
  Code: Integer;
begin
  Result := '';
  Exe := ExpandConstant('{app}\{#AppExe}');
  if not FileExists(Exe) then
    exit;
  if not Exec(Exe, '--quit-if-idle', '', SW_HIDE, ewWaitUntilTerminated, Code) then
    exit;
  if Code = EXIT_BUSY then
    Result := 'Offcut Helper is downloading a video or holding one for the page. Let it finish, then run this setup again.'
  else if Code <> 0 then
    Result := 'Offcut Helper could not be closed. Close it from its icon near the clock, then run this setup again.';
end;

// Uninstalling: the helper quits whatever it is doing.
function InitializeUninstall(): Boolean;
var
  Exe: String;
  Code: Integer;
begin
  Result := True;
  Exe := ExpandConstant('{app}\{#AppExe}');
  if FileExists(Exe) then
    Exec(Exe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

; Inno Setup script for My Todo Widget  (https://jrsoftware.org/isinfo.php)
; Build:  1) cargo build --release      2) iscc installer\my-todo-widget.iss
; Output: dist\my-todo-widget-setup-<version>.exe

#define MyAppName "My Todo Widget"
#define MyAppVersion "3.0.0"
#define MyAppExe "my-todo-widget.exe"

[Setup]
AppId={{218DE17A-356B-467F-A22A-01DBCD47BC16}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
DefaultDirName={autopf}\{#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=my-todo-widget-setup-{#MyAppVersion}
SetupIconFile=..\icon.ico
UninstallDisplayIcon={app}\{#MyAppExe}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"
Name: "italian"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"

[CustomMessages]
english.StartWithWindows=Start My Todo Widget when Windows starts
french.StartWithWindows=Lancer My Todo Widget au démarrage de Windows
spanish.StartWithWindows=Iniciar My Todo Widget con Windows
german.StartWithWindows=My Todo Widget mit Windows starten
english.DeleteData=Also delete your tasks and settings?
french.DeleteData=Supprimer aussi vos tâches et vos paramètres ?
spanish.DeleteData=¿Eliminar también tus tareas y ajustes?
german.DeleteData=Aufgaben und Einstellungen ebenfalls löschen?

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "startup"; Description: "{cm:StartWithWindows}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\target\release\{#MyAppExe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExe}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent

[Code]
procedure StopApp;
var rc: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#MyAppExe}', '', SW_HIDE, ewWaitUntilTerminated, rc);
end;

function InitializeSetup(): Boolean;
begin
  StopApp; // update / reinstall while the widget is running
  Result := True;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var cfg: string;
begin
  // The app registers/removes its own startup entry from the "Start with Windows" setting.
  // If the user unticked it here, start with that setting switched off.
  if CurStep = ssPostInstall then begin
    cfg := ExpandConstant('{userappdata}\my-todo-widget\config.json');
    if (not WizardIsTaskSelected('startup')) and (not FileExists(cfg)) then begin
      ForceDirectories(ExtractFileDir(cfg));
      SaveStringToFile(cfg, '{"autostart": false}', False);
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var d: string;
begin
  if CurUninstallStep = usUninstall then begin
    StopApp;
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'my-todo-widget');
  end;
  if CurUninstallStep = usPostUninstall then begin
    d := ExpandConstant('{userappdata}\my-todo-widget');
    if DirExists(d) and (not UninstallSilent) then
      if MsgBox(CustomMessage('DeleteData') + #13#10 + d, mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then begin
        // only the files this app created; unrelated files are never touched
        DeleteFile(d + '\config.json');
        DeleteFile(d + '\config.json.bak');
        DeleteFile(d + '\config.json.tmp');
        DeleteFile(d + '\config.json.corrupt');
        DeleteFile(d + '\background.jpg');
        DeleteFile(d + '\background.tmp.jpg');
        RemoveDir(d);
      end;
  end;
end;

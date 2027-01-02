; Disposable installation for the 1.7.1 -> Rust -> 1.7.1 test only.
; Deliberately no stable AppId, registration, shell folders, application launch,
; legacy uninstallation commands or process management.
#ifndef LabId
  #error Only build from the installed transition test
#endif
#define LabRoot "{src}\Trial"
#define LabApp LabRoot + "\Local\Programs\Fluo"

[Setup]
AppId=Fluo-Transition-{#LabId}
AppName=Fluo Transition Lab
#ifdef Handover
AppVersion=2.0.0-lab
OutputBaseFilename=HandoverLab
; Appending would inherit the earlier uninstall action. This lab accounts
; for every remaining owned file and shortcut before replacing the log.
UninstallLogMode=overwrite
#else
AppVersion=1.7.1
OutputBaseFilename=TransitionLab
#endif
DefaultDirName={#LabApp}
UsePreviousAppDir=no
UsePreviousLanguage=no
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
Compression=none
CloseApplications=no
RestartApplications=no
Uninstallable=yes
CreateUninstallRegKey=no

[Files]
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs; Excludes: "portable.txt,Data\*"

#ifndef Handover
; A harmless substitute for an obsolete action in the legacy uninstall log.
[UninstallDelete]
Type: files; Name: "{app}\old-log-only.test"
#endif

[Icons]
Name: "{#LabRoot}\Menu\Fluo"; Filename: "{app}\Fluo.exe"
Name: "{#LabRoot}\Menu\Fluo — инструкция"; Filename: "{app}\Инструкция.html"
Name: "{#LabRoot}\Desktop\Fluo"; Filename: "{app}\Fluo.exe"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := 'Expected a new temporary Fluo test directory';
  if not WizardSilent then Exit;
  if CompareText(ExpandConstant('{app}'), ExpandConstant('{#LabApp}')) <> 0 then Exit;
  if not FileExists(ExpandConstant('{src}\{#LabId}.lab')) then Exit;
#ifdef Handover
  if not FileExists(ExpandConstant('{app}\unins000.dat')) then Exit;
  if CompareText(GetSHA256OfFile(ExpandConstant('{app}\unins000.dat')), '{#Handover}') <> 0 then Exit;
#else
  if DirExists(ExpandConstant('{#LabRoot}')) or FileExists(ExpandConstant('{#LabRoot}')) then Exit;
#endif
  Result := '';
end;

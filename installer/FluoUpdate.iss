; Маленький установщик-обновление Fluo (Inno Setup 6).
; Содержит только изменённые файлы и ставит их поверх уже установленной программы.
; Сборка: make-patch.ps1 (передаёт AppVersion, BaseVersion, SourceDir, OutDir).

#define AppName "Fluo — Visual Novel Library"
#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
#ifndef BaseVersion
  #define BaseVersion "?"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\dist\patch\files"
#endif
#ifndef OutDir
  #define OutDir "..\..\dist"
#endif

[Setup]
; Тот же AppId, что и у полного установщика: обновление находит папку установки само.
AppId={{6F3C2A51-8E4B-4C1D-9B2A-F1E0C0D4A7B3}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Fluo
DefaultDirName={autopf}\Fluo
UsePreviousAppDir=yes
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
OutputDir={#OutDir}
OutputBaseFilename=Fluo-{#AppVersion}-Update
SetupIconFile=..\Fluo.App\Assets\fluo.ico
UninstallDisplayIcon={app}\Fluo.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
MinVersion=10.0.19041
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
CloseApplications=force
RestartApplications=no

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Run]
Filename: "{app}\Fluo.exe"; Description: "{cm:LaunchProgram,Fluo}"; Flags: nowait postinstall skipifsilent

[Messages]
russian.WelcomeLabel2=Будет установлено обновление Fluo до версии {#AppVersion} (для установленной версии {#BaseVersion}).%n%nЗаменяются только изменённые файлы программы. Библиотека, настройки и скриншоты не затрагиваются.

[Code]
const
  UninstKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F3C2A51-8E4B-4C1D-9B2A-F1E0C0D4A7B3}_is1';

function InitializeSetup(): Boolean;
begin
  Result := RegKeyExists(HKCU, UninstKey) or RegKeyExists(HKLM, UninstKey);
  if not Result then
    MsgBox('Fluo не найден на этом компьютере.' + #13#10 +
           'Обновление ставится только поверх установленной программы — запустите полный установщик Fluo-{#AppVersion}-Setup.exe.' + #13#10#13#10 +
           'Для portable-версии распакуйте архив обновления в папку с программой.', mbError, MB_OK);
end;

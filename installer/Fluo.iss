; Установщик Fluo — Visual Novel Library (Inno Setup 6)
; Сборка: build.ps1 (публикует приложение в dist\Fluo и вызывает ISCC)

#define AppName "Fluo — Visual Novel Library"
#define AppShort "Fluo"
#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\dist\Fluo"
#endif
#ifndef OutDir
  #define OutDir "..\..\dist"
#endif

[Setup]
AppId={{6F3C2A51-8E4B-4C1D-9B2A-F1E0C0D4A7B3}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Fluo
DefaultDirName={autopf}\Fluo
DefaultGroupName=Fluo
DisableProgramGroupPage=yes
OutputDir={#OutDir}
OutputBaseFilename=Fluo-{#AppVersion}-Setup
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
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs; Excludes: "portable.txt,Data\*"

[Icons]
Name: "{autoprograms}\Fluo"; Filename: "{app}\Fluo.exe"
Name: "{autoprograms}\Fluo — инструкция"; Filename: "{app}\Инструкция.html"
Name: "{autodesktop}\Fluo"; Filename: "{app}\Fluo.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Fluo.exe"; Description: "{cm:LaunchProgram,Fluo}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{cmd}"; Parameters: "/C taskkill /IM Fluo.Upscaler.exe /F"; Flags: runhidden; RunOnceId: "KillUpscaler"

[Messages]
russian.WelcomeLabel2=Будет установлен [name/ver].%n%nFluo — персональная библиотека визуальных новелл: запуск игр, учёт времени, данные VNDB, скриншоты, статистика и встроенное масштабирование изображения.%n%nДанные библиотеки хранятся в %LOCALAPPDATA%\Fluo и не удаляются при удалении программы.

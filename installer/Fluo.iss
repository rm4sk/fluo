; Установщик Fluo — Visual Novel Library (Inno Setup 6, Rust 2.0+)
; Совместим с установленной версией 1.7.1 (тот же AppId, поддержка /CURRENTUSER и /ALLUSERS).
; Полностью перезаписывает журнал удаления (UninstallLogMode=overwrite), чтобы не наследовать
; устаревший taskkill /F из 1.7.1, и безопасно очищает только известные файлы среды .NET 1.7.1.
#ifndef PayloadDir
  #error Build with build.ps1 -Iscc or scripts\New-PreviewSetup.ps1
#endif
#ifndef AppVersion
  #define AppVersion "2.0.0"
#endif
#ifndef OutputName
  #define OutputName "Fluo-" + AppVersion + "-Setup"
#endif

[Setup]
#ifdef LabBuild
AppId=FluoStableLab-{#LabId}
DefaultDirName={src}\TestApp
UsePreviousAppDir=no
UsePreviousLanguage=no
DisableDirPage=yes
PrivilegesRequired=lowest
CloseApplications=no
CreateUninstallRegKey=no
Compression=lzma2/normal
#else
AppId={{6F3C2A51-8E4B-4C1D-9B2A-F1E0C0D4A7B3}
DefaultDirName={autopf}\Fluo
UsePreviousAppDir=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
CloseApplications=yes
Compression=lzma2/ultra64
#endif
AppName=Fluo — Visual Novel Library
AppVersion={#AppVersion}
AppVerName=Fluo — Visual Novel Library {#AppVersion}
AppPublisher=Fluo
DefaultGroupName=Fluo
DisableProgramGroupPage=yes
SetupIconFile=..\Fluo.App\Assets\fluo.ico
UninstallDisplayIcon={app}\Fluo.exe
OutputBaseFilename={#OutputName}
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
RestartApplications=no
AllowCancelDuringInstall=no
Uninstallable=yes
; Do not inherit v1.7.1 [UninstallRun] taskkill /IM Fluo.Upscaler.exe /F.
UninstallLogMode=overwrite

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Messages]
russian.WelcomeLabel2=Будет установлен [name/ver].%n%nFluo — персональная библиотека визуальных новелл: запуск игр, учёт времени, данные VNDB, скриншоты, статистика и встроенное масштабирование изображения.%n%nДанные библиотеки хранятся в %LOCALAPPDATA%\Fluo и не удаляются при обновлении или удалении программы.
english.WelcomeLabel2=This will install [name/ver] on your computer.%n%nFluo is a personal visual novel library with playtime tracking, VNDB sync, screenshots, statistics, and built-in D3D11 upscaling.%n%nYour library data is stored in %LOCALAPPDATA%\Fluo and is preserved during updates and uninstallation.

[CustomMessages]
russian.PortableFolder=Выбранная папка содержит переносимую (portable) версию Fluo. Для обновления portable-версии используйте Fluo-{#AppVersion}-portable.zip.
english.PortableFolder=The selected folder contains a portable Fluo installation. Use Fluo-{#AppVersion}-portable.zip to update a portable copy.
russian.PreviewFolder=Выбранная папка принадлежит отдельной сборке Fluo Rust Preview. Выберите папку основной версии Fluo.
english.PreviewFolder=The selected folder belongs to an isolated Fluo Rust Preview build. Choose the main Fluo folder instead.
russian.LinkedFolder=Нельзя устанавливать или удалять Fluo через символическую ссылку или точку соединения.
english.LinkedFolder=Fluo cannot be installed or removed through a symbolic link or junction point.
russian.InUse=Закройте Fluo и встроенный апскейлер, затем повторите установку.
english.InUse=Close Fluo and the built-in upscaler, then retry setup.
russian.UninstallBusy=Закройте Fluo и встроенный апскейлер перед удалением.
english.UninstallBusy=Close Fluo and the built-in upscaler before uninstalling.

#ifndef LabBuild
[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
#endif

[InstallDelete]
#ifndef LabBuild
; Remove the obsolete 1.7.1 Start Menu HTML guide shortcut.
Type: files; Name: "{autoprograms}\Fluo — инструкция.lnk"
#endif

#include "Legacy171Cleanup.iss"

[Files]
Source: "{#PayloadDir}\Fluo.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\Upscaler\Fluo.Upscaler.exe"; DestDir: "{app}\Upscaler"; Flags: ignoreversion
Source: "{#PayloadDir}\Upscaler\FSR_LICENSE.txt"; DestDir: "{app}\Upscaler"; Flags: ignoreversion
Source: "{#PayloadDir}\Upscaler\ANIME4K_LICENSE.txt"; DestDir: "{app}\Upscaler"; Flags: ignoreversion
Source: "{#PayloadDir}\Upscaler\UPSCALER_IPC.md"; DestDir: "{app}\Upscaler"; Flags: ignoreversion

#ifndef LabBuild
[Icons]
Name: "{autoprograms}\Fluo"; Filename: "{app}\Fluo.exe"
Name: "{autodesktop}\Fluo"; Filename: "{app}\Fluo.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Fluo.exe"; Description: "{cm:LaunchProgram,Fluo}"; Flags: nowait postinstall skipifsilent
#endif

[Code]
function GetFileAttributesW(Name: String): LongWord;
  external 'GetFileAttributesW@kernel32.dll stdcall';
function CreateFileW(Name: String; Access, Share, Security, Disposition, Flags, Template: LongWord): LongWord;
  external 'CreateFileW@kernel32.dll stdcall';
function OpenMutexW(Access: LongWord; Inherit: Boolean; Name: String): LongWord;
  external 'OpenMutexW@kernel32.dll stdcall';
function CloseHandle(Handle: LongWord): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function Linked(Name: String): Boolean;
var
  Attr: LongWord;
begin
  Attr := GetFileAttributesW(Name);
  Result := (Attr <> $FFFFFFFF) and ((Attr and $400) <> 0);
end;

function InstanceRunning(): Boolean;
var
  Handle: LongWord;
begin
  Result := False;
  Handle := OpenMutexW($00100000, False, 'Fluo.VNLauncher.SingleInstance');
  if Handle <> 0 then begin
    CloseHandle(Handle);
    Result := True;
  end;
end;

function FileLocked(Name: String): Boolean;
var
  Handle: LongWord;
begin
  Result := False;
  if not FileExists(Name) then Exit;
  Handle := CreateFileW(Name, $80000000, 0, 0, 3, 0, 0);
  if Handle = $FFFFFFFF then begin
    Result := True;
    Exit;
  end;
  CloseHandle(Handle);
end;

function BusyAt(Base: String): Boolean;
begin
  Result := InstanceRunning() or
    FileLocked(Base + '\Fluo.exe') or
    FileLocked(Base + '\Upscaler\Fluo.Upscaler.exe');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Base: String;
begin
  Result := '';
  Base := ExpandConstant('{app}');
  if Linked(Base) or Linked(Base + '\Upscaler') then begin
    Log('Fluo setup guard rejected a symlink or junction destination');
    Result := CustomMessage('LinkedFolder');
    Exit;
  end;
  if FileExists(Base + '\portable.txt') or DirExists(Base + '\Data') then begin
    Log('Fluo setup guard refused to overwrite a portable installation');
    Result := CustomMessage('PortableFolder');
    Exit;
  end;
  if FileExists(Base + '\FluoPreview.id') then begin
    Log('Fluo setup guard refused to overwrite an isolated preview installation');
    Result := CustomMessage('PreviewFolder');
    Exit;
  end;
  if BusyAt(Base) then begin
    Log('Fluo setup guard detected a running Fluo instance or locked binary');
    Result := CustomMessage('InUse');
  end;
end;

function InitializeUninstall(): Boolean;
var
  Base, Reason: String;
begin
  Base := ExpandConstant('{app}');
  Reason := '';
  if Linked(Base) or Linked(Base + '\Upscaler') then
    Reason := CustomMessage('LinkedFolder')
  else if BusyAt(Base) then
    Reason := CustomMessage('UninstallBusy');
  Result := Reason = '';
  if not Result then begin
    Log('Fluo uninstall guard rejected the operation');
    SuppressibleMsgBox(Reason, mbError, MB_OK, IDOK);
  end;
end;
; Isolated, per-user preview. Stable Fluo 1.7.1 has its own AppId and installer in the tagged sources.
#ifndef PayloadDir
  #error Build with scripts\New-PreviewSetup.ps1
#endif

#define InstallId "C521CEE8-FB4C-4EBC-8153-809A0E8D7DD5"
#ifdef LabBuild
  #define Location "{src}\TestApp"
#else
  #define Location "{localappdata}\Programs\Fluo Rust Preview"
#endif

[Setup]
#ifdef LabBuild
AppId=FluoLab-{#LabId}
#else
AppId={{C521CEE8-FB4C-4EBC-8153-809A0E8D7DD5}
#endif
AppName=Fluo Rust Preview
AppVersion={#PreviewVersion}
AppVerName=Fluo Rust Preview {#PreviewNumber}
AppPublisher=Fluo
DefaultDirName={#Location}
UsePreviousAppDir=no
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
SetupIconFile=..\Fluo.App\Assets\fluo.ico
UninstallDisplayIcon={app}\Fluo.exe
OutputBaseFilename={#OutputName}
Compression=lzma2/normal
SolidCompression=yes
WizardStyle=modern
CloseApplications=no
RestartApplications=no
AllowCancelDuringInstall=no
#ifdef LabBuild
Uninstallable=yes
CreateUninstallRegKey=no
UsePreviousLanguage=no
#endif

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
russian.UninstallBusy=Закройте Fluo Rust Preview перед удалением.
english.UninstallBusy=Close Fluo Rust Preview before uninstalling.
russian.UninstallUnknown=Не удалось подтвердить папку или версию Fluo Rust Preview. Удаление отменено.
english.UninstallUnknown=Could not verify the Fluo Rust Preview folder or version. Removal was cancelled.
russian.InvalidFolder=Выберите отдельную папку Fluo Rust Preview. Установка поверх другой программы запрещена.
english.InvalidFolder=Use the dedicated Fluo Rust Preview folder. Setup cannot replace another application.
russian.InUse=Закройте Fluo Rust Preview и повторите установку.
english.InUse=Close Fluo Rust Preview and retry setup.
russian.Older=Установлена более новая версия Preview или повреждён номер сборки. Проверьте папку программы.
english.Older=A newer preview is installed or its version marker is unreadable. Check the program folder.

[Files]
Source: "{#PayloadDir}\Fluo.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\Upscaler\Fluo.Upscaler.exe"; DestDir: "{app}\Upscaler"; Flags: ignoreversion
Source: "{#PayloadDir}\Upscaler\FSR_LICENSE.txt"; DestDir: "{app}\Upscaler"; Flags: ignoreversion
Source: "{#PayloadDir}\Upscaler\ANIME4K_LICENSE.txt"; DestDir: "{app}\Upscaler"; Flags: ignoreversion
Source: "{#PayloadDir}\Upscaler\UPSCALER_IPC.md"; DestDir: "{app}\Upscaler"; Flags: ignoreversion
; Keep the marker next to the retained profile so reinstall can identify it.
Source: "FluoPreview.id"; DestDir: "{app}"; Flags: ignoreversion uninsneveruninstall
Source: "{#PayloadDir}\FluoPreview.build"; DestDir: "{app}"; Flags: ignoreversion uninsneveruninstall

#ifndef LabBuild
[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Icons]
Name: "{userprograms}\Fluo Rust Preview"; Filename: "{app}\Fluo.exe"
Name: "{userdesktop}\Fluo Rust Preview"; Filename: "{app}\Fluo.exe"; Tasks: desktopicon
#endif

[Code]
function FileAttributes(Name: String): LongWord;
  external 'GetFileAttributesW@kernel32.dll stdcall';
function OpenLock(Name: String; Access, Share, Security, Disposition, Flags, Template: LongWord): LongWord;
  external 'CreateFileW@kernel32.dll stdcall';
function CloseLock(Handle: LongWord): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function Linked(Name: String): Boolean;
var
  Attr: LongWord;
begin
  Attr := FileAttributes(Name);
  Result := (Attr <> $FFFFFFFF) and ((Attr and $400) <> 0);
end;

function OwnedFolder(Base: String): Boolean;
var
  Id: AnsiString;
begin
  Result := False;
  if (CompareText(Base, ExpandConstant('{#Location}')) <> 0) or Linked(Base) then Exit;
  if not DirExists(Base) then begin
    Result := True;
    Exit;
  end;
  if Linked(Base + '\Upscaler') or Linked(Base + '\FluoPreview.id') or
     DirExists(Base + '\Data') or FileExists(Base + '\portable.txt') then Exit;
  if not LoadStringFromFile(Base + '\FluoPreview.id', Id) then Exit;
  Result := Trim(String(Id)) = '{#InstallId}';
end;

function SupportedBuild(Value: String): Boolean;
var
  Number: Integer;
begin
  { New-PreviewSetup writes a positive, unpadded decimal with no line endings. }
  Number := StrToIntDef(Value, 0);
  Result := (Number > 0) and (Number <= {#PreviewNumber}) and
    (IntToStr(Number) = Value);
end;

function Available(Base: String): Boolean;
var
  LockFile: String;
  Handle: LongWord;
begin
  LockFile := Base + '\Fluo.preview.lock';
  Result := False;
  if Linked(LockFile) or DirExists(LockFile) then Exit;
  if FileExists(LockFile) then begin
    Handle := OpenLock(LockFile, $80000000, 0, 0, 3, 0, 0);
    if Handle = $FFFFFFFF then Exit;
    CloseLock(Handle);
  end;
  Result := True;
end;

function InitializeUninstall(): Boolean;
var
  Base: String;
  Id, Build: AnsiString;
  Reason: String;
begin
  Base := ExpandConstant('{app}');
  Reason := '';
  if Linked(Base) or Linked(Base + '\Upscaler') or
     Linked(Base + '\FluoPreview.id') or Linked(Base + '\FluoPreview.build') or
     not LoadStringFromFile(Base + '\FluoPreview.id', Id) or
     (Trim(String(Id)) <> '{#InstallId}') or
     not LoadStringFromFile(Base + '\FluoPreview.build', Build) or
     not SupportedBuild(String(Build)) then
    Reason := CustomMessage('UninstallUnknown')
  else if not Available(Base) then
    Reason := CustomMessage('UninstallBusy');
  Result := Reason = '';
  if not Result then begin
    Log('Fluo preview uninstall guard rejected the operation');
    SuppressibleMsgBox(Reason, mbError, MB_OK, IDOK);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Base: String;
  Build: AnsiString;
begin
  Result := '';
  Base := ExpandConstant('{app}');
  if not OwnedFolder(Base) then begin
    Log('Fluo preview guard rejected destination');
    Result := CustomMessage('InvalidFolder');
    Exit;
  end;
  if DirExists(Base) and
    (Linked(Base + '\FluoPreview.build') or
     not LoadStringFromFile(Base + '\FluoPreview.build', Build) or
     not SupportedBuild(String(Build))) then begin
    Log('Fluo preview guard refused an older build or unknown installed version');
    Result := CustomMessage('Older');
    Exit;
  end;
  if not Available(Base) then begin
    Log('Fluo preview guard found a running instance');
    Result := CustomMessage('InUse');
  end;
end;

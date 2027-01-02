#Requires -Version 7.3
# Read-only inspection of a disposable Windows user. No setup, uninstall,
# registry writes, shortcut creation or application launch is performed.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Repository,
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory)][ValidateSet('Clean','Installed','Removed','Reinstalled','SelfTest')][string]$State,
    [ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$ProfileHash
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $Repository).Path
$archivePath=(Resolve-Path -LiteralPath $Archive).Path
$package=& (Join-Path $root 'scripts\Test-PreviewPackage.ps1') -Archive $archivePath
$expectedId=(Get-Content -LiteralPath (Join-Path $root 'installer\FluoPreview.id') -Raw).Trim()
if ($expectedId -cne 'C521CEE8-FB4C-4EBC-8153-809A0E8D7DD5') {throw 'Unexpected Preview AppId'}
$expected=@{}
$zip=[IO.Compression.ZipFile]::OpenRead($archivePath)
try {
    foreach ($name in $package.Paths) {
        $stream=$zip.GetEntry("$($package.Prefix)$name").Open()
        try { $expected[$name]=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)) }
        finally { $stream.Dispose() }
    }
} finally { $zip.Dispose() }

function Test-FluoObservation([string]$Phase,[hashtable]$Seen,[string]$Previous) {
    $present=$Phase -in 'Installed','Reinstalled'
    if ($present) {
        if (!$Seen.Registered -or !$Seen.Command -or !$Seen.Menu -or $Seen.Version -cne $package.Version) {
            throw 'Unexpected registration, uninstaller or Start menu shortcut'
        }
        foreach ($name in $expected.Keys) {
            if ($Seen.Files[$name] -ne $expected[$name]) {throw "Program file mismatch: $name"}
        }
    } elseif ($Seen.Registered -or $Seen.MenuExists -or $Seen.DesktopExists -or $Seen.Files.Count -or $Seen.Command) {
        throw 'Found unexpected application files, shortcut or uninstall entry'
    }
    if ($Phase -eq 'Clean') {
        if ($Seen.Directory) {throw 'Expected a fresh VM with no Preview directory'}
        return
    }
    if ($Seen.Id -cne $expectedId -or $Seen.Build -cne [string]$package.Number) {throw 'Wrong ownership or version marker'}
    if (!$Seen.Profile) {throw 'Close the launcher after changing its appearance on this VM first'}
    if ($Phase -ne 'Installed' -and (!$Previous -or $Seen.Profile -ne $Previous)) {throw 'Profile contents changed'}
}

if ($State -eq 'SelfTest') {
    # Exercise result validation without consulting the local installation or registry.
    $case=@{Files=@{}}
    Test-FluoObservation Clean $case ''
    $case=@{Directory=$true;Registered=$true;Menu=$true;MenuExists=$true;Command=$true;Files=$expected.Clone()
        Version=$package.Version;Id=$expectedId;Build=[string]$package.Number;Profile='before'}
    Test-FluoObservation Installed $case ''
    Test-FluoObservation Reinstalled $case 'before'
    $refusals=0
    foreach ($key in 'Registered','Command','Menu','Version','Id','Build','Profile','Files') {
        $bad=$case.Clone()
        $bad[$key]=if ($key -eq 'Files') {@{}} else {$null}
        try {Test-FluoObservation Reinstalled $bad 'before'} catch {$refusals++}
    }
    $case=@{Directory=$true;Id=$expectedId;Build=[string]$package.Number;Files=@{};Profile='before'}
    Test-FluoObservation Removed $case 'before'
    foreach ($key in 'Registered','MenuExists','DesktopExists','Command') {
        $bad=$case.Clone()
        $bad[$key]=$true
        try {Test-FluoObservation Removed $bad 'before'} catch {$refusals++}
    }
    try {Test-FluoObservation Removed $case 'different'} catch {$refusals++}
    if ($refusals -ne 13) {throw 'An invalid observation passed validation'}
    return 'Verified 4 synthetic phases and 13 refusals. No Windows registration tested.'
}

if (!$IsWindows -or ![Environment]::Is64BitProcess) {throw 'Use PowerShell 7 x64 on Windows'}
$folder=Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs\Fluo Rust Preview'
$exe=Join-Path $folder 'Fluo.exe'
$key='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{'+$expectedId+'}_is1'
$menu=Join-Path ([Environment]::GetFolderPath('Programs')) 'Fluo Rust Preview.lnk'
$desktop=Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Fluo Rust Preview.lnk'
$observation=@{
    Directory=(Test-Path -LiteralPath $folder)
    Registered=(Test-Path -LiteralPath $key)
    MenuExists=(Test-Path -LiteralPath $menu)
    DesktopExists=(Test-Path -LiteralPath $desktop)
    Files=@{}
}
if ($observation.MenuExists) {
    $shell=New-Object -ComObject WScript.Shell
    $observation.Menu=($shell.CreateShortcut($menu).TargetPath -eq $exe)
}
if ($observation.Registered) {
    $record=Get-ItemProperty -LiteralPath $key
    $observation.Version=$record.DisplayVersion
    $uninstall=([string]$record.UninstallString).Trim('"')
    $observation.Command=($uninstall -and [IO.Path]::GetDirectoryName($uninstall) -eq $folder -and
        [IO.Path]::GetFileName($uninstall) -match '^unins\d+\.exe$' -and (Test-Path -LiteralPath $uninstall -PathType Leaf))
}
if ($observation.Directory -and $State -ne 'Clean') {
    foreach ($name in $expected.Keys) {
        $path=Join-Path $folder $name
        if (Test-Path -LiteralPath $path -PathType Leaf) { $observation.Files[$name]=(Get-FileHash -LiteralPath $path).Hash }
    }
    $observation.Id=[IO.File]::ReadAllText((Join-Path $folder 'FluoPreview.id')).Trim()
    $observation.Build=[IO.File]::ReadAllText((Join-Path $folder 'FluoPreview.build')).Trim()
    $hashes=foreach ($name in 'library.db','settings.json') {
        (Get-FileHash -LiteralPath (Join-Path $folder "PreviewData\$name")).Hash
    }
    $observation.Profile=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::ASCII.GetBytes(($hashes -join ':'))))
}
Test-FluoObservation $State $observation $ProfileHash
[pscustomobject]@{Version=$package.Version;State=$State;Files=$observation.Files.Count;ProfileHash=$observation.Profile}

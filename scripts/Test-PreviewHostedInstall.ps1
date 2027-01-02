#Requires -Version 7.3
# Only the manual GitHub-hosted job may exercise the normal per-user installer.
# Never reuse a previous installation or run a command read from the registry.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Archive)
$ErrorActionPreference='Stop'
if (!$IsWindows -or ![Environment]::Is64BitProcess -or $env:GITHUB_ACTIONS -cne 'true' -or
    $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or $env:FLUO_RUNNER -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or !$env:RUNNER_TEMP) {
    throw 'Requires a manually dispatched job on a disposable GitHub-hosted Windows runner'
}
$repo=Split-Path -Parent $PSScriptRoot
$probe=Join-Path $PSScriptRoot 'Test-PreviewRegistration.ps1'
$package=& (Join-Path $PSScriptRoot 'Test-PreviewPackage.ps1') -Archive $Archive
$out=Join-Path $repo 'target\preview'
$setup=Join-Path $out "Fluo-Rust-Preview-$($package.Number)-Setup.exe"
$folder=Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs\Fluo Rust Preview'
$profile=Join-Path $folder 'PreviewData'
$remove=Join-Path $folder 'unins000.exe'
$argsProbe=@{Repository=$repo;Archive=$Archive}
function Assert-FluoLocalFile([string]$Path) {
    $file=Get-Item -LiteralPath $Path
    if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Expected an ordinary local installer file'
    }
}
function Invoke-FluoSetupPhase([string]$Executable, [string]$Name) {
    Assert-FluoLocalFile $Executable
    $log=Join-Path $env:RUNNER_TEMP "$Name.log"
    $process=Start-Process -FilePath $Executable -WindowStyle Hidden -PassThru -Wait -ArgumentList @(
        '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-',("/LOG=""$log"""))
    if ($process.ExitCode) {throw "Failed setup phase $Name ($($process.ExitCode))"}
}
if ((Resolve-Path -LiteralPath $Archive).Path -ne (Join-Path $out "Fluo-Rust-Preview-$($package.Number).zip")) {
    throw 'Expected the ZIP produced by this job'
}
Assert-FluoLocalFile $setup
$setupHash=(Get-FileHash -LiteralPath $setup).Hash
& $probe @argsProbe -State Clean
Invoke-FluoSetupPhase $setup 'FluoInstall'
if (((Get-Item -LiteralPath $folder).Attributes -band [IO.FileAttributes]::ReparsePoint) -or
    (Test-Path -LiteralPath $profile)) {throw 'Expected an empty new profile location'}
Assert-FluoLocalFile $remove
Assert-FluoLocalFile (Join-Path $folder 'unins000.dat')
# Test ownership and byte preservation. Never open a launcher or a user's database.
[void][IO.Directory]::CreateDirectory($profile)
[IO.File]::WriteAllText((Join-Path $profile 'library.db'),'disposable profile sentinel')
[IO.File]::WriteAllText((Join-Path $profile 'settings.json'),'{"Theme":"Lagoon"}')
$first=& $probe @argsProbe -State Installed
if ($first.Files -ne $package.Files -or !$first.ProfileHash) {throw 'Installed profile was not observed'}
$first
Invoke-FluoSetupPhase $remove 'FluoRemove'
& $probe @argsProbe -State Removed -ProfileHash $first.ProfileHash
if ((Get-FileHash -LiteralPath $setup).Hash -ne $setupHash) {throw 'Installer changed during the test'}
Invoke-FluoSetupPhase $setup 'FluoInstallAgain'
& $probe @argsProbe -State Reinstalled -ProfileHash $first.ProfileHash

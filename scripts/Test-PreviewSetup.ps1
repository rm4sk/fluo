#Requires -Version 7.3
# Exercise Inno's actual file copying without shortcuts, registration or running the application.
param(
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory)][string]$Compiler,
    [Parameter(Mandatory)][string]$TestRoot
)
$ErrorActionPreference='Stop'
$root=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TestRoot)
if(Test-Path -LiteralPath $root){throw 'Use a new test directory'}
[void][IO.Directory]::CreateDirectory($root)
$target=Join-Path $root 'TestApp'
$other=Join-Path $root 'Other'
$setup=& (Join-Path $PSScriptRoot 'New-PreviewSetup.ps1') -Archive $Archive -OutputDirectory $root -Compiler $Compiler -TestBuild
if ($setup.Name -notlike '*-Lab.exe' -or $setup.DirectoryName -ne $root) { throw 'Refusing to run a non-test build' }
function Invoke-FluoPreviewTestInstall([string]$CaseName,[string]$Directory,[bool]$ExpectFailure) {
    $log=Join-Path $root "$CaseName.log"
    $process=Start-Process -FilePath $setup.FullName -WindowStyle Hidden -PassThru -ArgumentList @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-',("/DIR=""$Directory"""),("/LOG=""$log"""))
    if (!$process.WaitForExit(90000)) { throw "Setup timeout. See $log" }
    if ($ExpectFailure) {
        if ($process.ExitCode -notin 7,8 -or !(Select-String -Quiet -SimpleMatch -Path $log -Pattern 'Fluo preview guard')) { throw "Guard failed for $CaseName. See $log" }
    } elseif ($process.ExitCode) { throw "Setup failed for $CaseName. See $log" }
}
Invoke-FluoPreviewTestInstall 'redirect' $other $true
if(Test-Path -LiteralPath $other){throw 'Unexpected installation path'}
[void][IO.Directory]::CreateDirectory($target)
$foreign=Join-Path $target 'Fluo.exe'
[IO.File]::WriteAllText($foreign,'foreign')
Invoke-FluoPreviewTestInstall 'foreign' $target $true
if ([IO.File]::ReadAllText($foreign) -ne 'foreign') {throw 'Overwrote an existing application'}
[IO.File]::Delete($foreign)
$targetInfo=Get-Item -LiteralPath $target
$targetInfo.Delete()
Invoke-FluoPreviewTestInstall 'clean' $target $false
if(!(Test-Path -LiteralPath "$target\FluoPreview.id")){throw 'Missing install marker'}
$profile=Join-Path $target 'PreviewData'
[void][IO.Directory]::CreateDirectory($profile)
[IO.File]::WriteAllText("$profile\settings.json",'{"Theme":"Lagoon"}')
[IO.File]::WriteAllText("$target\custom.txt",'preserve')
$lock=[IO.File]::Open("$target\Fluo.preview.lock",'CreateNew','ReadWrite','ReadWrite')
try {Invoke-FluoPreviewTestInstall 'busy' $target $true} finally {$lock.Dispose()}
Invoke-FluoPreviewTestInstall 'upgrade' $target $false
$revision=Join-Path $target 'FluoPreview.build'
$installed=[IO.File]::ReadAllText($revision)
if ($installed -cnotmatch '\A[1-9][0-9]*\z'){throw 'Invalid build number'}
$badNumbers=[ordered]@{
    negative='-1'; zero='0'; sign='+1'; padding='01'; hexadecimal='$1'
    whitespace="1`r`n"; overflow='2147483648'; empty=''
}
foreach ($test in $badNumbers.GetEnumerator()) {
    [IO.File]::WriteAllText($revision,$test.Value)
    Invoke-FluoPreviewTestInstall $test.Key $target $true
    if ([IO.File]::ReadAllText($revision) -cne $test.Value) {throw "Changed build number in $($test.Key)"}
}
[IO.File]::WriteAllText($revision,([int]$installed + 1).ToString())
Invoke-FluoPreviewTestInstall 'downgrade' $target $true
if ([int][IO.File]::ReadAllText($revision) -ne ([int]$installed + 1)){throw 'Overwrote newer build'}
[IO.File]::WriteAllText($revision,$installed)
if([IO.File]::ReadAllText("$profile\settings.json") -ne '{"Theme":"Lagoon"}' -or [IO.File]::ReadAllText("$target\custom.txt") -ne 'preserve'){throw 'User data changed'}
$payloadNames=(& (Join-Path $PSScriptRoot 'Test-PreviewPackage.ps1') -Archive $Archive).Paths
function Test-FluoInstalledPayload {
    $zip=[IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Archive).Path)
    try{
        foreach($entry in $zip.Entries) {
            $stream=$entry.Open()
            try { $expected=(Get-FileHash -InputStream $stream).Hash } finally { $stream.Dispose() }
            if((Get-FileHash -LiteralPath (Join-Path $target $entry.FullName)).Hash -ne $expected){throw "Installed bytes differ for $($entry.FullName)"}
        }
    } finally {$zip.Dispose()}
}
Test-FluoInstalledPayload
# Only the compiler output in the fresh test directory may supply this uninstaller.
$uninstaller=Join-Path $target 'unins000.exe'
$journal=Join-Path $target 'unins000.dat'
$owned=@{}
foreach ($path in $uninstaller,$journal) {
    $file=Get-Item -LiteralPath $path
    if ($file.DirectoryName -ne $target -or $file.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'Expected a local lab uninstaller and journal'
    }
    $owned[$path]=(Get-FileHash -LiteralPath $path).Hash
}
# Also protect the archive folder and files the installer has never owned.
[void][IO.Directory]::CreateDirectory((Join-Path $target 'PreviewBackups'))
[IO.File]::WriteAllText((Join-Path $target 'PreviewBackups\keep.fluobackup'),'keep')
[IO.File]::WriteAllText((Join-Path $profile 'library.db'),'test profile')
$kept=@{}
foreach($name in 'PreviewData\settings.json','PreviewData\library.db','PreviewBackups\keep.fluobackup',
        'custom.txt','FluoPreview.id','FluoPreview.build','Fluo.preview.lock') {
    $kept[$name]=(Get-FileHash -LiteralPath (Join-Path $target $name)).Hash
}
function Test-FluoRetainedFiles {
    foreach ($name in $kept.Keys) {
        if ((Get-FileHash -LiteralPath (Join-Path $target $name)).Hash -ne $kept[$name]) {
            throw "Changed local data $name"
        }
    }
}
function Invoke-FluoPreviewTestRemove([string]$CaseName, [bool]$ExpectFailure) {
    foreach ($folder in $root,$target) {
        if ((Get-Item -LiteralPath $folder).Attributes -band [IO.FileAttributes]::ReparsePoint) {throw 'Linked lab folder'}
    }
    foreach ($path in $owned.Keys) {
        if (((Get-Item -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            (Get-FileHash -LiteralPath $path).Hash -ne $owned[$path]) {throw 'Uninstaller changed'}
    }
    $log=Join-Path $root "$CaseName.log"
    $process=Start-Process -FilePath $uninstaller -WindowStyle Hidden -PassThru -Wait -ArgumentList @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',("/LOG=""$log"""))
    if ($ExpectFailure) {
        if (!(Select-String -Quiet -SimpleMatch -LiteralPath $log -Pattern 'Fluo preview uninstall guard')) {
            throw "Uninstall guard failed for $CaseName"
        }
        Test-FluoInstalledPayload
    } elseif ($process.ExitCode) {throw "Uninstall failed. See $log"}
}
$busy=[IO.File]::Open("$target\Fluo.preview.lock",'Open','ReadWrite','ReadWrite')
try {Invoke-FluoPreviewTestRemove 'remove-busy' $true} finally {$busy.Dispose()}
Test-FluoRetainedFiles
[IO.File]::WriteAllText($revision,'invalid')
try {Invoke-FluoPreviewTestRemove 'remove-unknown' $true} finally {[IO.File]::WriteAllText($revision,$installed)}
Test-FluoRetainedFiles
$marker=Join-Path $target 'FluoPreview.id'
$identity=[IO.File]::ReadAllBytes($marker)
[IO.File]::WriteAllText($marker,'unrelated app')
try {Invoke-FluoPreviewTestRemove 'remove-foreign' $true} finally {[IO.File]::WriteAllBytes($marker,$identity)}
Test-FluoRetainedFiles
Invoke-FluoPreviewTestRemove 'remove' $false
foreach($name in $payloadNames + @('unins000.exe','unins000.dat')) {
    if (Test-Path -LiteralPath (Join-Path $target $name)) {throw "Unexpected file after removal: $name"}
}
Test-FluoRetainedFiles
Invoke-FluoPreviewTestInstall 'reinstall' $target $false
Test-FluoInstalledPayload
Test-FluoRetainedFiles
"Passed isolated install, repeat install, uninstall, reinstall, $($badNumbers.Count + 7) refusal cases, ownership and data checks"

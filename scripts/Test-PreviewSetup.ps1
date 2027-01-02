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
$package=& (Join-Path $PSScriptRoot 'Test-PreviewPackage.ps1') -Archive $Archive
$setup=& (Join-Path $PSScriptRoot 'New-PreviewSetup.ps1') -Archive $Archive -OutputDirectory $root -Compiler $Compiler -TestBuild
if ($setup.Name -notlike '*-Lab.exe' -or $setup.DirectoryName -ne $root) { throw 'Refusing to run a non-test build' }

function Test-FluoInstalledPayload {
    $zip=[IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Archive).Path)
    try{
        foreach($name in $package.Paths) {
            $stream=$zip.GetEntry("$($package.Prefix)$name").Open()
            try { $expected=(Get-FileHash -InputStream $stream).Hash } finally { $stream.Dispose() }
            if((Get-FileHash -LiteralPath (Join-Path $target $name)).Hash -ne $expected){throw "Installed bytes differ for $name"}
        }
    } finally {$zip.Dispose()}
}

if ($package.Stable) {
    function Invoke-FluoStableTestInstall([string]$CaseName,[string]$Directory,[bool]$ExpectFailure) {
        $log=Join-Path $root "$CaseName.log"
        $process=Start-Process -FilePath $setup.FullName -WindowStyle Hidden -PassThru -ArgumentList @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-',("/DIR=""$Directory"""),("/LOG=""$log"""))
        if (!$process.WaitForExit(90000)) { throw "Setup timeout. See $log" }
        if ($ExpectFailure) {
            if ($process.ExitCode -notin 7,8 -or !(Select-String -Quiet -SimpleMatch -Path $log -Pattern 'Fluo setup guard')) { throw "Guard failed for $CaseName. See $log" }
        } elseif ($process.ExitCode) { throw "Setup failed for $CaseName. See $log" }
    }

    # Refuse portable and isolated Preview destinations before modifying anything.
    [void][IO.Directory]::CreateDirectory($other)
    [IO.File]::WriteAllText((Join-Path $other 'portable.txt'),'portable')
    Invoke-FluoStableTestInstall 'portable' $other $true
    [IO.File]::Delete((Join-Path $other 'portable.txt'))
    [IO.File]::WriteAllText((Join-Path $other 'FluoPreview.id'),'C521CEE8-FB4C-4EBC-8153-809A0E8D7DD5')
    Invoke-FluoStableTestInstall 'preview' $other $true
    [IO.File]::Delete((Join-Path $other 'FluoPreview.id'))
    [IO.Directory]::Delete($other)

    # Install first so we have a real Inno unins000.dat owned by this Lab AppId,
    # then overlay simulated C# 1.7.1 legacy files, locale dirs, legacy docs and user files.
    Invoke-FluoStableTestInstall 'clean' $target $false
    Test-FluoInstalledPayload
    [void][IO.Directory]::CreateDirectory((Join-Path $target 'Upscaler\Shaders'))
    [void][IO.Directory]::CreateDirectory((Join-Path $target 'Licenses'))
    [void][IO.Directory]::CreateDirectory((Join-Path $target 'ru'))
    [void][IO.Directory]::CreateDirectory((Join-Path $target 'ja'))
    $legacyFiles = @(
        'coreclr.dll','createdump.exe','Fluo.deps.json','Fluo.runtimeconfig.json',
        'LICENSE.txt','THIRD_PARTY_NOTICES.txt','Инструкция.html',
        'Licenses\FSR_LICENSE.txt','Licenses\ANIME4K_LICENSE.txt',
        'Upscaler\createdump.exe','Upscaler\THIRD_PARTY.md','Upscaler\Shaders\FSR_LICENSE.txt',
        'ru\PresentationCore.resources.dll','ja\PresentationCore.resources.dll'
    )
    foreach ($rel in $legacyFiles) { [IO.File]::WriteAllText((Join-Path $target $rel),'legacy-171') }
    [IO.File]::WriteAllText((Join-Path $target 'custom.txt'),'keep-user')
    [IO.File]::WriteAllText((Join-Path $target 'ru\user-note.txt'),'keep-in-locale')

    # Refuse while Fluo.exe is locked.
    $busyInstall=[IO.File]::Open((Join-Path $target 'Fluo.exe'),'Open','ReadWrite','None')
    try { Invoke-FluoStableTestInstall 'busy-install' $target $true } finally { $busyInstall.Dispose() }

    # Upgrade over simulated 1.7.1 installation.
    Invoke-FluoStableTestInstall 'upgrade-171' $target $false
    Test-FluoInstalledPayload
    foreach ($rel in $legacyFiles) {
        if (Test-Path -LiteralPath (Join-Path $target $rel)) { throw "Legacy 1.7.1 file survived upgrade: $rel" }
    }
    foreach ($emptyDir in 'ja','Licenses','Upscaler\Shaders') {
        if (Test-Path -LiteralPath (Join-Path $target $emptyDir)) { throw "Empty legacy dir survived upgrade: $emptyDir" }
    }
    if ([IO.File]::ReadAllText((Join-Path $target 'custom.txt')) -cne 'keep-user' -or
        [IO.File]::ReadAllText((Join-Path $target 'ru\user-note.txt')) -cne 'keep-in-locale') {
        throw 'User files were modified during upgrade'
    }
    if (Test-Path -LiteralPath (Join-Path $target 'unins001.dat')) {
        throw 'Expected UninstallLogMode=overwrite to replace unins000.dat rather than creating unins001.dat'
    }
    $journal=Join-Path $target 'unins000.dat'
    $journalAscii=[Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($journal))
    foreach ($enc in [Text.Encoding]::UTF8,[Text.Encoding]::Unicode) {
        $pat=[Text.Encoding]::Latin1.GetString($enc.GetBytes('taskkill'))
        if ($journalAscii.Contains($pat,[StringComparison]::OrdinalIgnoreCase)) {
            throw 'Uninstall log must not contain taskkill'
        }
    }

    # Refuse uninstall while Upscaler binary is locked.
    $uninstaller=Join-Path $target 'unins000.exe'
    $busyRemove=[IO.File]::Open((Join-Path $target 'Upscaler\Fluo.Upscaler.exe'),'Open','ReadWrite','None')
    try {
        $log=Join-Path $root 'remove-busy.log'
        $p=Start-Process -FilePath $uninstaller -WindowStyle Hidden -PassThru -Wait -ArgumentList @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',("/LOG=""$log"""))
        if (!(Select-String -Quiet -SimpleMatch -LiteralPath $log -Pattern 'Fluo uninstall guard')) {
            throw 'Uninstall guard failed while Upscaler was locked'
        }
    } finally { $busyRemove.Dispose() }
    Test-FluoInstalledPayload

    # Clean uninstall must remove all 9 shipped files + uninstaller while preserving user files.
    $log=Join-Path $root 'remove.log'
    $p=Start-Process -FilePath $uninstaller -WindowStyle Hidden -PassThru -Wait -ArgumentList @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',("/LOG=""$log"""))
    if ($p.ExitCode) { throw "Uninstall failed. See $log" }
    $deadline=(Get-Date).AddSeconds(20)
    while ((Test-Path -LiteralPath $uninstaller) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 150 }
    foreach ($name in $package.Paths + @('unins000.exe','unins000.dat')) {
        if (Test-Path -LiteralPath (Join-Path $target $name)) { throw "Unexpected file after removal: $name" }
    }
    if ([IO.File]::ReadAllText((Join-Path $target 'custom.txt')) -cne 'keep-user' -or
        [IO.File]::ReadAllText((Join-Path $target 'ru\user-note.txt')) -cne 'keep-in-locale') {
        throw 'User files were lost during uninstall'
    }

    # Clean reinstall.
    Invoke-FluoStableTestInstall 'reinstall' $target $false
    Test-FluoInstalledPayload
    return "Passed stable setup lab: legacy 1.7.1 cleanup ($($legacyFiles.Count) files + 3 dirs), overwrite unins000.dat (no taskkill), 4 refusal guards, uninstall and reinstall"
}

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
$payloadNames=$package.Paths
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

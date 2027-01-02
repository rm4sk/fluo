#Requires -Version 7.3
# Disposable fixtures only. No installed version or user profile is needed.
param()
$ErrorActionPreference='Stop'
$audit=Join-Path $PSScriptRoot 'Get-PreviewTransitionFiles.ps1'
$temp=[IO.Directory]::CreateTempSubdirectory('FluoTransitionTest-')
$root=$temp.FullName
$install=Join-Path $root 'install'
$data=Join-Path $install 'Data'
$zipPath=Join-Path $root 'reference.zip'
$files=[ordered]@{
    'Fluo.exe'='original'
    'coreclr.dll'='unchanged'
    'Fluo.Core.dll'='modified'
    'portable.txt'='portable marker'
    'Data/settings.json'='private'
    'local.dll'='not listed'
    'Upscaler/Fluo.Upscaler.exe'='original'
    'Components/old.dll'='original'
    'settings.json'='user prefs'
}
function New-FluoSample([string]$Unexpected) {
    $stream=[IO.File]::Create($zipPath)
    try {
        $zip=[IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach($name in 'Fluo.exe','coreclr.dll','Fluo.Core.dll','portable.txt','settings.json','hostfxr.dll','Upscaler/Fluo.Upscaler.exe','Components/old.dll') {
                $writer=[IO.StreamWriter]::new($zip.CreateEntry("Fluo/$name").Open())
                try {
                    if ($name -eq 'coreclr.dll') {$writer.Write('unchanged')} else {$writer.Write('original')}
                } finally { $writer.Dispose() }
            }
            if ($Unexpected) {
                $extra=$zip.CreateEntry($Unexpected)
                if ($Unexpected -ne 'Fluo/Empty.dll') {
                    $stream=$extra.Open()
                    try { $stream.WriteByte(1) } finally { $stream.Dispose() }
                }
            }
        } finally { $zip.Dispose() }
    } finally { $stream.Dispose() }
    (Get-FileHash -LiteralPath $zipPath).Hash
}
try {
    [void][IO.Directory]::CreateDirectory($data)
    [void][IO.Directory]::CreateDirectory((Join-Path $install 'Upscaler'))
    [void][IO.Directory]::CreateDirectory((Join-Path $install 'Components'))
    foreach($name in $files.Keys) { [IO.File]::WriteAllText((Join-Path $install $name),$files[$name]) }
    $digest=New-FluoSample ''
    $result=@(& $audit -Installation $install -ReferenceZip $zipPath -ReferenceSha256 $digest)
    $expected=@{'Fluo.exe'='Replacement';'coreclr.dll'='LegacyMatch';'Fluo.Core.dll'='KeepModified';
        'portable.txt'='Protected';'settings.json'='Protected';'hostfxr.dll'='Missing'
        'Upscaler/Fluo.Upscaler.exe'='Replacement';'Components/old.dll'='LegacyMatch'}
    if ($result.Count -ne $expected.Count) {throw 'Unexpected entry count'}
    foreach ($row in $result) {
        if ($row.Status -ne $expected[$row.Path]) {throw "Wrong status $($row.Path)"}
    }
    foreach ($bad in 'WrongDigest','Fluo/../other.dll','Fluo/CORECLR.dll','Fluo/Data/x.dll','Fluo/a.dll:stream','Fluo/CON.dll','Fluo/ends./file.dll','Elsewhere/x.dll',
        'Fluo/Components','Fluo/coreclr.dll/other.dll','Fluo//bad.dll','Fluo/Empty.dll') {
        $digest=if ($bad -eq 'WrongDigest') {'0'*64} else {New-FluoSample $bad}
        $refused=$false
        try { $null=& $audit -Installation $install -ReferenceZip $zipPath -ReferenceSha256 $digest }
        catch { $refused=$_.Exception.Message -like 'Reference*' }
        if (!$refused) { throw "Accepted unexpected archive $bad" }
    }
    foreach ($name in $files.Keys) {
        if ([IO.File]::ReadAllText((Join-Path $install $name)) -cne $files[$name]) {throw "File modified: $name"}
    }
    'Verified eight file classifications and twelve refusals. All nine sample files unchanged.'
} finally {
    foreach ($name in $files.Keys) { [IO.File]::Delete((Join-Path $install $name)) }
    [IO.File]::Delete($zipPath)
    [IO.Directory]::Delete((Join-Path $install 'Upscaler'))
    [IO.Directory]::Delete((Join-Path $install 'Components'))
    [IO.Directory]::Delete($data)
    [IO.Directory]::Delete($install)
    $temp.Delete()
}

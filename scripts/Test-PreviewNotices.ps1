#Requires -Version 7.3
# Exercise the notice collector with known inputs. No build or registry access.
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'PreviewNotices.ps1')
$lab=[IO.Directory]::CreateTempSubdirectory('FluoNotices-')
$src=Join-Path $lab.FullName 'src'
$tables=Join-Path $src 'unicode_tables'
$files=[Collections.Generic.List[string]]::new()
function Add-SampleNotice([string]$Name,[string]$Text) {
    $file=Join-Path $lab.FullName $Name
    [IO.File]::WriteAllText($file,$Text)
    $files.Add($file)
}
function Get-SampleText([string]$Name,[string]$Version='1.0.0') {
    $sample=[pscustomobject]@{name=$Name;version=$Version;license='MIT';manifest_path=(Join-Path $lab.FullName 'Cargo.toml')}
    $buffer=[Text.StringBuilder]::new()
    Add-FluoCrateNotice -Buffer $buffer -Package $sample
    $buffer.ToString()
}
function Confirm-MissingNotice([string]$Name='webview2-com',[string]$Version='0.40.0') {
    $rejected=$false
    try { $null=Get-SampleText $Name $Version }
    catch { $rejected=$_.Exception.Message -like 'Missing license text*' }
    if (!$rejected) {throw 'Expected rejection of unknown or incomplete package'}
}
try {
    Confirm-MissingNotice
    $bound=Get-SampleText 'webview2-com' '0.39.1'
    if (!$bound.Contains('Copyright (c) 2021 Bill Avery')) { throw 'Missing versioned notice' }
    Add-SampleNotice 'LICENSE.spdx' 'Supplemental data'
    Add-SampleNotice 'LICENSE.txt.old' 'do not ship'
    Add-SampleNotice 'NOTICE.local.txt' 'do not ship'
    Confirm-MissingNotice
    $expected='LICENSE.BSD-3-Clause','LICENSE.MIT','LICENSE_APACHE-2.0','LICENSE_MIT','COPYRIGHT','LICENSE-UNICODE','LICENSE-THIRD-PARTY','NOTICE','UNLICENSE'
    foreach ($name in $expected) {Add-SampleNotice $name "Text of [$name]"}
    $body=Get-SampleText 'test'
    foreach ($name in $expected) {
        if (!$body.Contains("Text of [$name]")) {throw "Missed $name"}
    }
    if ($body.Contains('do not ship') -or !$body.Contains('Supplemental data')) { throw 'Incorrect notice selection' }
    if ($body -cne (Get-SampleText 'test')) {throw 'Non-repeatable ordering'}
    # The root license and unrelated Unicode texts cannot replace the tables' notice.
    Confirm-MissingNotice 'regex-syntax' '0.8.12'
    [void][IO.Directory]::CreateDirectory($tables)
    Add-SampleNotice 'src/unicode_tables/LICENSE-UNICODE' ' '
    Add-SampleNotice 'src/unicode_tables/NOTICE' 'do not ship'
    Confirm-MissingNotice 'regex-syntax' '0.8.12'
    [IO.File]::WriteAllText((Join-Path $tables 'LICENSE-UNICODE'),'Text for generated tables')
    $unicode=Get-SampleText 'regex-syntax' '0.8.12'
    if (!$unicode.Contains('src/unicode_tables/LICENSE-UNICODE') -or
        !$unicode.Contains('Text for generated tables') -or $unicode.Contains('do not ship') -or
        (Get-SampleText 'test').Contains('Text for generated tables')) {throw 'Wrong nested notice selection'}
    Add-SampleNotice 'loader.dll' 'matched'
    Add-SampleNotice 'other.dll' 'different'
    $loader=Join-Path $lab.FullName 'loader.dll'
    $notice=Get-FluoLoaderNotice -Path $loader -Reference $loader -Version '1.0.0.1'
    if (!$notice.Contains('1.0.0.1') -or !$notice.Contains((Get-FileHash $loader).Hash)) {throw 'Missing loader identity'}
    $rejected=$false
    try { $null=Get-FluoLoaderNotice -Path $loader -Reference (Join-Path $lab.FullName 'other.dll') -Version '1.0.0.1' }
    catch { $rejected=$_.Exception.Message -like 'Unexpected WebView2 loader*' }
    if (!$rejected) {throw 'Unexpected loader accepted'}
    "Verified $($expected.Count) notice names, supplemental files, nested Unicode notice, fallback version and loader identity"
} finally {
    foreach ($file in $files) { [IO.File]::Delete($file) }
    if ([IO.Directory]::Exists($tables)) { [IO.Directory]::Delete($tables) }
    if ([IO.Directory]::Exists($src)) { [IO.Directory]::Delete($src) }
    $lab.Delete()
}

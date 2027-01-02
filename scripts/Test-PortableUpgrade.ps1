#Requires -Version 7.3
# Exercise both legacy and Rust file replacement only in a Rust-owned disposable test directory.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ReferenceZip,
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$Sha256,
    [string]$InstalledCompiler
)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$false
if (!$IsWindows -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') {
    throw 'Use PowerShell 7 x64 on Windows'
}
$base='f40e63f1088e4672ebfbbc91ef19857812dc670e'
$root=Split-Path -Parent $PSScriptRoot
$reference=(Resolve-Path -LiteralPath $ReferenceZip).Path
$zip=(Resolve-Path -LiteralPath $Archive).Path
if ((Get-FileHash -LiteralPath $reference).Hash -cne 'A623C1BCB08A5302788DCEFD143A8E844A9F90277735A5EBAC403E0DFDA451ED') {
    throw 'Expected the original Fluo-1.7.1-portable.zip'
}
if ((Get-FileHash -LiteralPath $zip).Hash -ne $Sha256) {throw 'Preview digest mismatch'}
$null=& (Join-Path $PSScriptRoot 'Test-PreviewPackage.ps1') -Archive $zip
$installer=git -C $root show "$base^{commit}:Fluo.App/Services/UpdateInstaller.cs"
if ($LASTEXITCODE -or !($installer -clike '*robocopy.exe $Src $AppDir /E /IS /IT /R:10 /W:1 /XD Data /NFL /NDL /NJH /NJS /NP *')) {
    throw 'Missing 1.7.1 history or unexpected copy command'
}
$test='portable_overlay_and_rollback'
$compiler=$null
if ($PSBoundParameters.ContainsKey('InstalledCompiler')) {
    $compiler=(Get-Item -LiteralPath $InstalledCompiler).FullName
    if ([IO.Path]::GetFileName($compiler) -ne 'ISCC.exe' -or ![IO.File]::Exists($compiler)) {
        throw 'Pass the full path to the Inno Setup compiler'
    }
    $test='installed::installed_switch_and_rollback'
}
$original=$env:FLUO_171_ARCHIVE,$env:FLUO_PREVIEW_ARCHIVE,$env:FLUO_PREVIEW_SHA256,$env:FLUO_TRANSITION_ISCC
Push-Location -LiteralPath $root
try {
    $env:FLUO_171_ARCHIVE=$reference
    $env:FLUO_PREVIEW_ARCHIVE=$zip
    $env:FLUO_PREVIEW_SHA256=$Sha256
    if ($compiler) { $env:FLUO_TRANSITION_ISCC=$compiler }
    $log=@(cargo test --locked --release --color never -p fluo-core --test portable_transition -- --ignored --nocapture --exact $test 2>&1)
    $code=$LASTEXITCODE
    $log | ForEach-Object {Write-Host "$_"}
    if ($code -or !($log -match '^test result: ok\. 1 passed; 0 failed')) {
        throw "Rehearsal failed or was skipped: $test"
    }
} finally {
    $env:FLUO_171_ARCHIVE,$env:FLUO_PREVIEW_ARCHIVE,$env:FLUO_PREVIEW_SHA256,$env:FLUO_TRANSITION_ISCC=$original
    Pop-Location
}

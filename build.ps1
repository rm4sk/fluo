#Requires -Version 7.3
# Build the Windows x64 preview. Never install, publish or update an existing copy.
[CmdletBinding()]
param(
    [string]$OutputDirectory = (Join-Path $PSScriptRoot 'target\preview'),
    [string]$Iscc
)
$ErrorActionPreference='Stop'
$output=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if ($Iscc) {
    $compiler=(Resolve-Path -LiteralPath $Iscc).Path
    if (!(Test-Path -LiteralPath $compiler -PathType Leaf)) {throw 'Expected the path to ISCC.exe'}
}

& (Join-Path $PSScriptRoot 'build-preview.ps1')
$archive=& (Join-Path $PSScriptRoot 'package-preview.ps1') -OutputDirectory $output
$null=& (Join-Path $PSScriptRoot 'scripts\Test-PreviewPackage.ps1') -Archive $archive.Path
$archive
if ($Iscc) {
    & (Join-Path $PSScriptRoot 'scripts\New-PreviewSetup.ps1') -Archive $archive.Path -Compiler $compiler -OutputDirectory $output
}

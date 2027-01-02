# Windows / PowerShell 7. Build a preview without installing or publishing it.
#Requires -Version 7.0
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'scripts\PreviewPaths.ps1')
function Invoke-FluoBuildStep {
    param([string]$Tool, [string[]]$Arguments)
    & $Tool @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Tool failed with code $LASTEXITCODE" }
}
Push-Location -LiteralPath $PSScriptRoot
try {
    Invoke-FluoBuildStep pnpm @('--dir','ui','install','--frozen-lockfile','--ignore-scripts')
    Invoke-FluoBuildStep pnpm @('--dir','ui','test')
    Invoke-FluoBuildStep pnpm @('--dir','ui','check')
    Invoke-FluoBuildStep pnpm @('--dir','ui','build')
    Invoke-FluoBuildStep cargo @('fmt','--all','--','--check')
    Invoke-FluoBuildStep cargo @('test','--workspace','--locked')
    Invoke-FluoBuildStep cargo @('clippy','--workspace','--all-targets','--all-features','--locked','--','-D','warnings')
    $previousFlags=$env:CARGO_ENCODED_RUSTFLAGS
    try {
        $env:CARGO_ENCODED_RUSTFLAGS=Get-FluoReleaseFlags
        Invoke-FluoBuildStep cargo @('build','--locked','--release','-p','fluo','-p','fluo-upscaler','--features','fluo/custom-protocol')
    } finally {
        $env:CARGO_ENCODED_RUSTFLAGS=$previousFlags
    }
} finally {
    Pop-Location
}

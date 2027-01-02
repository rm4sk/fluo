#Requires -Version 7.3
# Optional migration gate. Never run this as part of a Rust-only build.
[CmdletBinding()]
param()

$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$false
if (!$IsWindows -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') {
    throw 'Use PowerShell 7 x64 on Windows'
}
$root=Split-Path -Parent $PSScriptRoot
$base='f40e63f1088e4672ebfbbc91ef19857812dc670e'
$checkout=git -C $root rev-parse --show-toplevel 2>$null
if ($LASTEXITCODE -or !$checkout -or [IO.Path]::GetFullPath($checkout) -ne $root) {
    throw 'Use a full Git checkout of Fluo, not a standalone source archive'
}
git -C $root cat-file -e "$base^{commit}" 2>$null
if ($LASTEXITCODE) {throw 'Use a full Git checkout with the v1.7.1 reference commit'}
foreach ($program in 'cargo','dotnet','tar.exe','pwsh') {
    if (!(Get-Command $program -CommandType Application -ErrorAction SilentlyContinue)) {
        throw "Missing $program. See docs/RUST-INTEROP.md"
    }
}

# Cargo exits successfully even when a test filter no longer selects anything.
function Invoke-FluoReferenceTests([string[]]$Selection,[int]$Minimum) {
    $log=@(cargo test --locked --color never @Selection -- --ignored --test-threads=1 2>&1)
    $code=$LASTEXITCODE
    $log | ForEach-Object { Write-Host "$_" }
    $summary=@($log | Select-String '^test result: ok\. (\d+) passed')
    if ($code -or $summary.Count -ne 1 -or [int]$summary[0].Matches[0].Groups[1].Value -lt $Minimum) {
        throw "Missing or failed compatibility tests for $Selection"
    }
}

Push-Location -LiteralPath $root
try {
    Invoke-FluoReferenceTests @('-p','fluo-core','--test','upstream') 3
    Invoke-FluoReferenceTests @('-p','fluo','--bin','fluo','profile::upstream::upstream_171_stable_profiles') 1
    Invoke-FluoReferenceTests @('-p','fluo','--bin','fluo','vndb::vault::tests::upstream_171_token_exchange') 1

    # Compile only the pinned core in a disposable directory. The child shell
    # releases its assembly handle even if another version is loaded in the caller.
    $temp=[IO.Directory]::CreateTempSubdirectory('Fluo-171-')
    $tempParent=[IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath([IO.Path]::GetTempPath()))
    if ($temp.Parent.FullName -ne $tempParent -or !$temp.Name.StartsWith('Fluo-171-')) {throw 'Unexpected temporary root'}
    try {
        $archive=Join-Path $temp.FullName 'reference.tar'
        git archive --format=tar -o $archive $base Fluo.Core
        if ($LASTEXITCODE) {throw 'Cannot export the reference core'}
        tar.exe -xf $archive -C $temp.FullName
        if ($LASTEXITCODE) {throw 'Cannot extract the reference core'}
        $out=Join-Path $temp.FullName 'published'
        dotnet publish (Join-Path $temp.FullName 'Fluo.Core\Fluo.Core.csproj') --nologo -c Release -o $out
        if ($LASTEXITCODE) {throw 'Cannot build Fluo.Core 1.7.1'}
        & pwsh -NoProfile -NonInteractive -File "$PSScriptRoot\Test-TransitionAssets.ps1" -Reference "$out\Fluo.Core.dll"
        if ($LASTEXITCODE) {throw 'Release asset selection differs from the reference'}
    } finally {
        if ($temp.Parent.FullName -eq $tempParent -and $temp.Name.StartsWith('Fluo-171-') -and !$temp.LinkType) {
            Remove-Item -LiteralPath $temp.FullName -Recurse -Force
        }
    }
    'Compatibility verified against Fluo.Core 1.7.1'
} finally {
    Pop-Location
}

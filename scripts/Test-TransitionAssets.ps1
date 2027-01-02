#Requires -Version 7.3
# Optional reference comparison with a trusted, locally built Fluo.Core v1.7.1.
# Only synthetic release metadata is passed to the clients. No update is downloaded.
param([string]$Reference)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$false
if ($Reference) {
    $ref=(Resolve-Path -LiteralPath $Reference).Path
    if ([Diagnostics.FileVersionInfo]::GetVersionInfo($ref).ProductVersion -notmatch '^1\.7\.1(?:\+|$)') {throw 'Expected Fluo.Core v1.7.1'}
    Add-Type -Path $ref
}
$root=Split-Path -Parent $PSScriptRoot
$manifest=Join-Path $root 'Cargo.toml'
$graph=cargo metadata --manifest-path $manifest --offline --locked --format-version 1 --no-deps | ConvertFrom-Json
if ($LASTEXITCODE) {throw 'Cannot determine cargo target directory'}
cargo build --manifest-path $manifest --offline --locked -p fluo-core --example check_transition
if ($LASTEXITCODE) {throw 'Build check_transition after installing dependencies'}
$check=Join-Path $graph.target_directory 'debug\examples\check_transition.exe'

function Test-FluoAssetCase {
    param([string]$Case,[string[]]$Names,[string]$Portable,[string]$Setup,[switch]$Accept)
    $items=@(foreach($name in $Names){
        @{name=$name;size=256;state='uploaded';browser_download_url="https://github.com/rm4sk/fluo/releases/download/v2.0.0/$name"}
    })
    $doc=@{tag_name='v2.0.0';prerelease=$false;draft=$false;assets=$items} | ConvertTo-Json -Depth 4 -Compress
    $log=$doc | & $check 2>&1
    $exitCode=$LASTEXITCODE
    if ($Accept) {
        if ($exitCode -or $log -cnotcontains "$Portable (256 bytes)" -or $log -cnotcontains "$Setup (256 bytes)") {
            throw "Unexpected Rust selection for $Case ($log)"
        }
    } elseif ($exitCode -ne 1 -or "$log" -notlike '*Invalid(*') {
        throw "Expected an explicit refusal for $Case ($log)"
    }
    $zip=$null
    $exe=$null
    if ($Reference) {
        $assets=[Collections.Generic.List[Fluo.Core.Updates.ReleaseAsset]]::new()
        foreach ($item in $items) {
            $assets.Add([Fluo.Core.Updates.ReleaseAsset]::new($item.name,$item.browser_download_url,$item.size))
        }
        $release=[Fluo.Core.Updates.UpdateInfo]::new([version]'2.0.0','v2.0.0','Fixture','','https://example.invalid',$null,$assets)
        $zip=$release.PickAsset($true).Name
        $exe=$release.PickAsset($false).Name
        if ($Portable -cne [string]$zip -or $Setup -cne [string]$exe) { throw "Unexpected C# selection for $Case ($zip, $exe)" }
    }
    [pscustomobject]@{Case=$Case;RustPairAccepted=$Accept.IsPresent;Portable171=$zip;Installed171=$exe}
}
$zip='Fluo-2.0.0-portable.zip'
$setup='Fluo-2.0.0-Setup.exe'
$patch='Fluo-2.0.0-update-from-1.7.1.zip'
$update='Fluo-2.0.0-Update.exe'
$preview='Fluo-Rust-Preview-37.zip'
$previewSetup='Fluo-Rust-Preview-37-Setup.exe'
$source='Fluo-Rust-Preview-37-Source.zip'
Test-FluoAssetCase 'full' @($zip,$setup) $zip $setup -Accept
Test-FluoAssetCase 'full reversed' @('SHA256SUMS.txt',$setup,$zip) $zip $setup -Accept
Test-FluoAssetCase 'full after patch' @($patch,$update,$zip,$setup) $zip $setup
Test-FluoAssetCase 'patch alone' @($update,$patch) $patch $update
Test-FluoAssetCase 'preview alone' @($preview,$previewSetup) $preview $previewSetup
Test-FluoAssetCase 'preview first' @($preview,$previewSetup,$zip,$setup) $zip $previewSetup
Test-FluoAssetCase 'full first' @($zip,$setup,$preview,$previewSetup) $zip $setup
Test-FluoAssetCase 'source first' @($source,$patch,$update) $source $update
Test-FluoAssetCase 'no package' @('README.md','SHA256SUMS.txt') '' ''

#Requires -Version 7.0
# Run after build-preview.ps1 with the same Windows x64 GNU toolchain.
param([string]$OutputDirectory = (Join-Path $PSScriptRoot 'target\preview'))

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'scripts\PreviewPaths.ps1')
. (Join-Path $PSScriptRoot 'scripts\PreviewNotices.ps1')
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
Push-Location -LiteralPath $PSScriptRoot
try {
    $metadata = cargo metadata --offline --locked --format-version 1 --filter-platform x86_64-pc-windows-gnu --features 'fluo/custom-protocol'
    if ($LASTEXITCODE -ne 0) { throw 'Build Fluo before packaging it' }
    $graph = $metadata | ConvertFrom-Json -Depth 100
    $app = $graph.packages | Where-Object { !$_.source -and $_.name -eq 'fluo' }
    $isPreview = $app.version -match '^\d+\.\d+\.\d+-dev\.(\d+)$'
    $isStable = $app.version -match '^\d+\.\d+\.\d+$'
    if (!$isPreview -and !$isStable) { throw "Unexpected workspace version $($app.version)" }
    $bundle = if ($isPreview) {
        Join-Path $output "Fluo-Rust-Preview-$($Matches[1]).zip"
    } else {
        Join-Path $output "Fluo-$($app.version)-portable.zip"
    }
    if (Test-Path -LiteralPath $bundle) { throw "Archive already exists at $bundle" }

    # Never enumerate the build folder. A local launch can leave a private profile there.
    $release = Join-Path $graph.target_directory 'release'
    $readmeSource = if ($isPreview) { Join-Path $PSScriptRoot 'docs\RUST-PORT.md' } else { Join-Path $PSScriptRoot 'README.md' }
    $files = [ordered]@{
        'Fluo.exe' = Join-Path $release 'fluo.exe'
        'Upscaler/Fluo.Upscaler.exe' = Join-Path $release 'fluo-upscaler.exe'
        'Upscaler/FSR_LICENSE.txt' = Join-Path $PSScriptRoot 'Fluo.Upscaler\Shaders\FSR_LICENSE.txt'
        'Upscaler/ANIME4K_LICENSE.txt' = Join-Path $PSScriptRoot 'Fluo.Upscaler\Shaders\ANIME4K_LICENSE.txt'
        'Upscaler/UPSCALER_IPC.md' = Join-Path $PSScriptRoot 'docs\UPSCALER_IPC.md'
        'WebView2Loader.dll' = Join-Path $release 'WebView2Loader.dll'
        'README.md' = $readmeSource
        'LICENSE' = Join-Path $PSScriptRoot 'LICENSE'
    }
    foreach ($path in $files.Values) {
        if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing $path" }
    }
    foreach ($name in 'Fluo.exe','Upscaler/Fluo.Upscaler.exe','WebView2Loader.dll') {
        Assert-FluoBinaryPaths -Path $files[$name]
        Assert-FluoBinaryMetadata -Name $name -Path $files[$name] -Version $app.version
    }
    $helperVersion = & $files['Upscaler/Fluo.Upscaler.exe'] --version
    if ($LASTEXITCODE -ne 0 -or $helperVersion -ne $app.version) { throw 'Rebuild the matching upscaler' }
    $notices = [Text.StringBuilder]::new()
    [void]$notices.AppendLine("Fluo $($app.version) - source and icon from rm4sk/fluo under MIT")
    [void]$notices.AppendLine('AMD FidelityFX Super Resolution 1.0 and Anime4K v3.2 by bloc97 - see Upscaler/*_LICENSE.txt')
    [void]$notices.AppendLine('Microsoft WebView2 Runtime and loader - https://developer.microsoft.com/microsoft-edge/webview2/')
    $webview=@($graph.packages | Where-Object name -CEQ 'webview2-com-sys')
    if ($webview.Count -ne 1) {throw 'Expected one webview2-com-sys package'}
    $reference=Join-Path (Split-Path -LiteralPath $webview[0].manifest_path) 'x64\WebView2Loader.dll'
    $loader=$files['WebView2Loader.dll']
    $loaderVersion=[Diagnostics.FileVersionInfo]::GetVersionInfo($loader).FileVersion
    [void]$notices.AppendLine((Get-FluoLoaderNotice -Path $loader -Reference $reference -Version $loaderVersion))
    [void]$notices.AppendLine((Get-Content -Raw -LiteralPath 'Fluo.App\Assets\Fonts\OFL.txt'))
    $ui=Get-Content -Raw -LiteralPath 'ui\dist\NOTICES.txt'
    if ([string]::IsNullOrWhiteSpace($ui)) {throw 'Build UI notices before packaging'}
    [void]$notices.AppendLine($ui)
    foreach ($package in $graph.packages) {
        if ($package.source) {Add-FluoCrateNotice -Buffer $notices -Package $package}
    }

    $prefix = if ($isStable) { 'Fluo/' } else { '' }
    [void][IO.Directory]::CreateDirectory($output)
    # Create mode rejects an existing path, even if another build just finished.
    $archive = [IO.Compression.ZipFile]::Open($bundle, [IO.Compression.ZipArchiveMode]::Create)
    try {
        # ZIP stores local wall-clock fields. Set them before opening each entry.
        $stamp=[DateTimeOffset]::new(1980,1,1,0,0,0,[TimeSpan]::Zero)
        foreach ($file in $files.GetEnumerator()) {
            $entry=$archive.CreateEntry("$prefix$($file.Key)")
            $entry.LastWriteTime=$stamp
            $inputFile=[IO.File]::OpenRead($file.Value)
            try {
                $destination=$entry.Open()
                try { $inputFile.CopyTo($destination) } finally { $destination.Dispose() }
            } finally { $inputFile.Dispose() }
        }
        $entry=$archive.CreateEntry("${prefix}NOTICES.txt")
        $entry.LastWriteTime=$stamp
        $writer = [IO.StreamWriter]::new($entry.Open())
        try { $writer.Write($notices.ToString()) } finally { $writer.Dispose() }
        if ($isStable) {
            $marker=$archive.CreateEntry("${prefix}portable.txt")
            $marker.LastWriteTime=$stamp
            $markerWriter = [IO.StreamWriter]::new($marker.Open(), [Text.UTF8Encoding]::new($false))
            try {
                $markerWriter.Write("Наличие этого файла включает portable-режим: данные хранятся в папке Data рядом с программой.`n")
            } finally { $markerWriter.Dispose() }
        }
    } finally {
        $archive.Dispose()
    }
    Get-FileHash -LiteralPath $bundle -Algorithm SHA256
} finally {
    Pop-Location
}

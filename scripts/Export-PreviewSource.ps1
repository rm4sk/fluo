#Requires -Version 7.3
# Export committed Rust sources only. No Cargo, pnpm or .NET installation required.
param([string]$OutputDirectory = (Join-Path $PSScriptRoot '..\target\source'))
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$out=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$prefix=git -C $root rev-parse --show-prefix
if ($LASTEXITCODE -or $prefix) {throw 'Run the script from a Fluo Git checkout'}
$revision=git -C $root rev-parse --verify HEAD
if ($LASTEXITCODE -or !$revision) {throw 'Expected a Git checkout with a committed build'}
$manifest=git -C $root show "$($revision):Cargo.toml"
$manifestText=$manifest -join "`n"
if ($LASTEXITCODE) { throw 'Expected a committed Cargo.toml' }
if ($manifestText -match '(?m)^version\s*=\s*"\d+\.\d+\.\d+-dev\.(\d+)"') {
    $destination=Join-Path $out "Fluo-Rust-Preview-$($Matches[1])-Standalone-Source.zip"
} elseif ($manifestText -match '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"') {
    $destination=Join-Path $out "Fluo-$($Matches[1])-Standalone-Source.zip"
} else {
    throw 'Expected a committed Fluo version'
}
if (Test-Path -LiteralPath $destination) {throw "Archive already exists at $destination"}

$files=@('Cargo.toml','Cargo.lock','LICENSE','README.md','.gitignore','.gitattributes','build.ps1','build-preview.ps1','package-preview.ps1',
    'docs/licenses/alloc-stdlib.txt','docs/licenses/selectors.txt','docs/licenses/webview2-com.txt','docs/licenses/winapi.txt',
    'docs/RUST-INTEROP.md','docs/RUST-PORT.md','docs/UPSCALER_IPC.md','.github/workflows/rust-preview.yml','.github/workflows/release.yml',
    'Fluo.Upscaler/THIRD_PARTY.md','installer/Fluo.iss','installer/Legacy171Cleanup.iss','installer/FluoPreview.id','installer/FluoPreview.iss','installer/TransitionLab.iss','Fluo.App/Assets/fluo.ico','Fluo.App/Assets/fluo.png',
    'Fluo.App/Assets/Fonts/GoogleSans-Regular.ttf','Fluo.App/Assets/Fonts/GoogleSans-Medium.ttf',
    'Fluo.App/Assets/Fonts/GoogleSans-SemiBold.ttf','Fluo.App/Assets/Fonts/GoogleSans-Bold.ttf',
    'Fluo.App/Assets/Fonts/GoogleSans-Italic.ttf','Fluo.App/Assets/Fonts/OFL.txt',
    'ui/index.html','ui/package.json','ui/pnpm-lock.yaml','ui/tsconfig.json','ui/vite.config.js','ui/build-notices.mjs',
    'ui/src/messages.json','ui/src/themes.json','crates/desktop/capabilities/title-bar.json',
    'crates/desktop/tauri.conf.json','crates/fluo-core/src/presets.json')
$trees=@('crates','ui/src','ui/tests','scripts','Fluo.Upscaler/Shaders')
$paths=$files+$trees
# Fail closed on new file types and symlinks, including in otherwise permitted folders.
$allowed=@('^crates/[\w./-]+\.(rs|sql|ps1)$','^crates/[\w-]+/Cargo\.toml$',
    '^ui/src/[\w./-]+\.(svelte|ts|css)$','^ui/tests/[\w./-]+\.mjs$',
    '^scripts/[\w-]+\.ps1$','^Fluo\.Upscaler/Shaders/[\w.-]+\.(glsl|h|hlsl|txt)$') -join '|'
$entries=git -C $root ls-tree -r $revision -- @paths
if ($LASTEXITCODE) {throw 'Could not list committed sources'}
$expected=[Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($entry in $entries) {
    if ($entry -notmatch '^100(644|755) blob [0-9a-f]+\t(.+)$') {throw "Unexpected Git entry $entry"}
    $path=$Matches[2]
    if (($path -cnotin $files -and $path -cnotmatch $allowed) -or !$expected.Add($path)) {
        throw "Unexpected or duplicate source path $path"
    }
}
foreach ($file in $files) {
    if (!$expected.Contains($file)) {throw "Missing source file $file"}
}
$temp=[IO.Directory]::CreateTempSubdirectory('FluoExport-')
$archive=Join-Path $temp.FullName 'source.zip'
try {
    git -C $root archive --format=zip "--output=$archive" $revision -- @paths
    if ($LASTEXITCODE) {throw 'Source archive creation failed'}
    $zip=[IO.Compression.ZipFile]::OpenRead($archive)
    try {
        foreach ($entry in $zip.Entries) {
            if ($entry.Name -and !$expected.Remove($entry.FullName)) {throw "Unexpected ZIP entry $($entry.FullName)"}
        }
        if ($expected.Count) {throw "Archive omitted $($expected.Count) files"}
    } finally { $zip.Dispose() }
    [void][IO.Directory]::CreateDirectory($out)
    [IO.File]::Copy($archive,$destination,$false)
    Get-Item -LiteralPath $destination
} finally {
    [IO.File]::Delete($archive)
    $temp.Delete()
}

#Requires -Version 7.3
# Smoke test the exact HEAD snapshot used for a standalone source handoff.
param([switch]$VerifyCheckout)
$ErrorActionPreference='Stop'
# Check the actual branch, including files outside the export list.
$root=Split-Path -Parent $PSScriptRoot
$tracked=@(git -C $root -c core.quotepath=false ls-tree -r --name-only HEAD)
if ($LASTEXITCODE -or !$tracked.Count) {throw 'Expected committed sources'}
$legacy=@($tracked -match '\.(cs|sln|slnx|csproj|xaml|vbproj|fsproj|manifest)$|^(make-patch\.ps1|installer/Fluo(Update)?\.iss)$')
if ($legacy.Count) {throw "Legacy build files still tracked ($($legacy.Count)), first: $($legacy[0])"}
$export=Join-Path $PSScriptRoot 'Export-PreviewSource.ps1'
$temp=[IO.Directory]::CreateTempSubdirectory('FluoSourceTest-')
$archive=$null
try {
    $archive=& $export -OutputDirectory $temp.FullName
    $first=(Get-FileHash -LiteralPath $archive.FullName).Hash
    $refused=$false
    try { $null=& $export -OutputDirectory $temp.FullName }
    catch { $refused=$_.Exception.Message -like 'Archive already exists*' }
    if (!$refused -or $first -ne (Get-FileHash -LiteralPath $archive.FullName).Hash) {
        throw 'Second export did not protect the first archive'
    }
    $zip=[IO.Compression.ZipFile]::OpenRead($archive.FullName)
    try {
        $paths=$zip.Entries.FullName
        foreach ($path in @('Cargo.lock','ui/pnpm-lock.yaml','ui/src/main.ts','crates/desktop/src/main.rs',
                'crates/fluo-core/src/lib.rs','crates/fluo-upscaler/src/main.rs','crates/fluo-upscale/src/lib.rs',
                'Fluo.App/Assets/Fonts/GoogleSans-Regular.ttf','Fluo.App/Assets/Fonts/OFL.txt',
                'Fluo.App/Assets/fluo.ico','Fluo.Upscaler/Shaders/Common.hlsl','build.ps1','README.md','build-preview.ps1','package-preview.ps1',
                'Fluo.Upscaler/THIRD_PARTY.md','LICENSE')) {
            if (!$zip.GetEntry($path).Length) {throw "Missing source file $path"}
        }
        if ($paths -match '\.(cs|sln|xaml|csproj|pdb|dll|exe|db|zip)$|(^|/)(PreviewData|target|node_modules|dist|\.git)/') {
            throw 'Unexpected build, profile or legacy files'
        }
        # Old documentation and screenshots belong to v1.7.1. Everything that
        # can affect the build must also reach someone using the source ZIP.
        $reference='^docs/(THIRD_PARTY_NOTICES\.txt|Инструкция\.html|screenshots/[^/]+\.jpg)$'
        $source=@($tracked -cnotmatch $reference)
        $packed=@($paths -notmatch '/$')
        $difference=@(Compare-Object $source $packed -CaseSensitive)
        if ($difference) {throw "Checkout and source ZIP differ: $($difference[0].InputObject)"}
        if ($VerifyCheckout) {
            # Include fonts, shaders, notices and data embedded with include_str!().
            # A clean checkout can have different bytes from git archive on Windows.
            $changed = foreach ($name in $packed) {
                $sourceHash=(Get-FileHash -LiteralPath (Join-Path $root $name)).Hash
                $stream=$zip.GetEntry($name).Open()
                try { $zipHash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)) }
                finally { $stream.Dispose() }
                if ($sourceHash -cne $zipHash) {$name}
            }
            if ($changed) {throw "Source byte mismatch in $(@($changed).Count) files, first: $(@($changed)[0])"}
            "All $($packed.Count) source files identical to checkout"
        }
        "Verified $($archive.Name) and refused overwrite"
    } finally { $zip.Dispose() }
} finally {
    if ($archive -and $archive.DirectoryName -eq $temp.FullName) { [IO.File]::Delete($archive.FullName) }
    $temp.Delete()
}

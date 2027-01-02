#Requires -Version 7.3
# Verify one freshly built unsigned GNU package, then repack from the same
# build outputs in a separate directory. Do not compare unrelated toolchains.
param([Parameter(Mandatory)][string]$Archive)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$path=(Resolve-Path -LiteralPath $Archive).Path
$package=& (Join-Path $PSScriptRoot 'Test-PreviewPackage.ps1') -Archive $path
$prefix=$package.Prefix
$zip=[IO.Compression.ZipFile]::OpenRead($path)
try {
    foreach ($name in 'Fluo.exe','Upscaler/Fluo.Upscaler.exe') {
        $stream=$zip.GetEntry("$prefix$name").Open()
        $header=[byte[]]::new(4096)
        try { $stream.ReadExactly($header,0,$header.Length) } finally { $stream.Dispose() }
        $pe=[BitConverter]::ToInt32($header,60)
        if ([BitConverter]::ToUInt32($header,$pe) -ne 0x4550 -or [BitConverter]::ToUInt32($header,($pe+8)) -ne 0) {
            throw "Unexpected PE signature or linker timestamp for $name"
        }
        if ([BitConverter]::ToUInt32($header,($pe+12)) -or [BitConverter]::ToUInt32($header,($pe+16))) {
            throw "Unexpected COFF symbol table in $name"
        }
    }
    foreach ($entry in $zip.Entries) {
        if ($entry.LastWriteTime.DateTime -ne [datetime]::new(1980,1,1)) {throw "Variable ZIP timestamp for $($entry.Name)"}
    }
} finally { $zip.Dispose() }

$temp=[IO.Directory]::CreateTempSubdirectory('FluoRepeat-')
$fileName=if ($package.Stable) {"Fluo-$($package.Version)-portable.zip"} else {"Fluo-Rust-Preview-$($package.Number).zip"}
$expected=Join-Path $temp.FullName $fileName
try {
    $second=& (Join-Path $root 'package-preview.ps1') -OutputDirectory $temp.FullName
    if ($second.Path -ne $expected -or (Get-FileHash -LiteralPath $path).Hash -ne $second.Hash) {
        throw 'Portable ZIP changed after repacking'
    }
    "Verified both PE timestamps and repeated ZIP hash $($second.Hash)"
} finally {
    [IO.File]::Delete($expected)
    $temp.Delete()
}

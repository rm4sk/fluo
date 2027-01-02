#Requires -Version 7.3
# Validate before extraction. No code from an archive is executed.
param(
    [Parameter(Mandatory)][string]$Archive,
    [string]$ExtractTo
)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'PreviewPaths.ps1')
$root=Split-Path -Parent $PSScriptRoot
$manifest=Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
$isPreview=$false
if ($manifest -match '(?m)^version\s*=\s*"(\d+\.\d+\.\d+-dev\.(\d+))"') {
    $isPreview=$true
    $version=$Matches[1]
    $number=$Matches[2]
} elseif ($manifest -match '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"') {
    $version=$Matches[1]
    $number=$null
} else {
    throw 'Expected a valid Fluo workspace version'
}
$prefix=if ($isPreview) {''} else {'Fluo/'}
$basePaths=@(Get-FluoPreviewFiles)
$expected=@(foreach ($p in $basePaths) { "$prefix$p" })
if (!$isPreview) { $expected += 'Fluo/portable.txt' }

$source=(Resolve-Path -LiteralPath $Archive).Path
$zip=[IO.Compression.ZipFile]::OpenRead($source)
try {
    $missing=[Collections.Generic.HashSet[string]]::new([string[]]$expected,[StringComparer]::Ordinal)
    foreach ($entry in $zip.Entries) {
        if (!$missing.Remove($entry.FullName) -or $entry.Length -lt 1 -or $entry.Length -gt 256MB) {
            throw "Unexpected or duplicate entry $($entry.FullName)"
        }
    }
    if ($missing.Count) {throw "Missing package files $($missing -join ', ')"}
    $temp=[IO.Directory]::CreateTempSubdirectory('FluoPE-')
    try {
        foreach ($name in 'Fluo.exe','WebView2Loader.dll','Upscaler/Fluo.Upscaler.exe') {
            $file=Join-Path $temp.FullName ([IO.Path]::GetFileName($name))
            [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry("$prefix$name"),$file)
            Assert-FluoBinaryPaths -Path $file
            $stream=[IO.File]::OpenRead($file)
            try {
                $pe=[System.Reflection.PortableExecutable.PEReader]::new($stream)
                try {
                    if ($pe.PEHeaders.CoffHeader.Machine -ne 'Amd64' -or !$pe.PEHeaders.PEHeader -or $pe.PEHeaders.CorHeader) {
                        throw "Expected a native Windows x64 image for $name"
                    }
                } finally { $pe.Dispose() }
            } finally { $stream.Dispose() }
            Assert-FluoBinaryMetadata -Name $name -Path $file -Version $version
            if ($name -eq 'WebView2Loader.dll') {
                $loaderVersion=[Diagnostics.FileVersionInfo]::GetVersionInfo($file).FileVersion
                $loaderHash=(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
            }
        }
    } finally {
        foreach ($name in 'Fluo.exe','WebView2Loader.dll','Fluo.Upscaler.exe') {
            [IO.File]::Delete((Join-Path $temp.FullName $name))
        }
        $temp.Delete()
    }
    $readmeMarker=if ($isPreview) {"Rust Preview $number "} else {"Fluo $version "}
    $required=@{'README.md'=$readmeMarker;'NOTICES.txt'="Fluo $version ";'LICENSE'='MIT'}
    foreach ($name in $required.Keys) {
        $reader=[IO.StreamReader]::new($zip.GetEntry("$prefix$name").Open())
        try {
            if (!$reader.ReadLine().Contains($required[$name])) {throw "Unexpected version or license in $name"}
            if ($name -eq 'NOTICES.txt') {
                if ($zip.GetEntry("$prefix$name").Length -gt 16MB) {throw 'Unexpected notice size'}
                $text=$reader.ReadToEnd()
                foreach ($id in '@lucide/svelte','@tauri-apps/api','esm-env','svelte','brotli','webview2-com','selectors','tauri-plugin-single-instance','regex-syntax') {
                    if ($text -cnotmatch ('(?m)^'+[regex]::Escape($id)+' \d+\.\d+\.\d+ ')) {throw "Missing notice for $id"}
                }
                if (!$text.Contains("Microsoft WebView2Loader.dll $loaderVersion (x64) SHA256 $loaderHash")) {
                    throw 'Missing notice for the bundled WebView2 loader'
                }
                # Check the entire data notice without requiring the author's Cargo cache.
                # Review the pinned text when upgrading regex-syntax (0.8.12).
                $label="src/unicode_tables/LICENSE-UNICODE`n"
                $normalized=$text.Replace("`r`n","`n")
                $index=$normalized.IndexOf($label,[StringComparison]::Ordinal)
                $begin=$index+$label.Length
                $last="written authorization of the copyright holder.`n"
                $end=$normalized.IndexOf($last,$begin,[StringComparison]::Ordinal)
                if ($index -lt 0 -or $end -lt $begin) { throw 'Missing notice for Unicode tables' }
                $body=[Text.Encoding]::UTF8.GetBytes($normalized.Substring($begin,$end-$begin+$last.Length))
                $hash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($body))
                if ($hash -cne '74DB5BAF44A41B1000312C673544B3374E4198AF5605C7F9080A402CEC42CFA3') {
                    throw 'Missing notice for Unicode tables or unexpected text'
                }
            }
        }
        finally { $reader.Dispose() }
    }
    if ($ExtractTo) {
        $folder=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($ExtractTo)
        if (Test-Path -LiteralPath $folder) {throw 'Use a new empty extraction path'}
        [void][IO.Directory]::CreateDirectory($folder)
        [void][IO.Directory]::CreateDirectory((Join-Path $folder 'Upscaler'))
        foreach ($name in $basePaths) {
            [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry("$prefix$name"),(Join-Path $folder $name))
        }
    }
    [pscustomobject]@{Version=$version; Number=$number; Stable=(!$isPreview); Prefix=$prefix; Files=$basePaths.Count; Paths=$basePaths}
} finally { $zip.Dispose() }

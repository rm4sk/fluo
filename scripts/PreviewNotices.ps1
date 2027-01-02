# Crates published without their repository's license file. Versions are
# explicit so an upgrade cannot silently borrow a previous version's notice.
function Get-FluoCrateSupplement([string]$Id) {
    switch -CaseSensitive ($Id) {
        'alloc-stdlib 0.3.0' {
            # https://github.com/dropbox/rust-alloc-no-stdlib/blob/0a81fd6928ea3b33c8cd484aa4575d50ffb98012/LICENSE
            return 'alloc-stdlib.txt'
        }
        'selectors 0.41.0' {
            # https://www.mozilla.org/MPL/2.0/ as referenced by selectors/lib.rs
            return 'selectors.txt'
        }
        'webview2-com 0.39.1' { return 'webview2-com.txt' }
        'webview2-com-sys 0.39.1' {
            # https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE
            return 'webview2-com.txt'
        }
        'webview2-com-macros 0.8.1' {
            # https://github.com/wravery/webview2-rs/blob/dffa41a8a46d3f5565eefbff2de57d38d399f158/LICENSE
            return 'webview2-com.txt'
        }
        'winapi-x86_64-pc-windows-gnu 0.4.0' {
            # https://github.com/retep998/winapi-rs/blob/0.3.9/LICENSE-MIT
            return 'winapi.txt'
        }
    }
}

function Get-FluoLoaderNotice {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Reference,
        [Parameter(Mandatory)][string]$Version
    )
    $hash=(Get-FileHash -LiteralPath $Path -Algorithm SHA256 -ErrorAction Stop).Hash
    if ($hash -cne (Get-FileHash -LiteralPath $Reference -Algorithm SHA256 -ErrorAction Stop).Hash) {
        throw 'Unexpected WebView2 loader for the locked webview2-com-sys package'
    }
    "Microsoft WebView2Loader.dll $Version (x64) SHA256 $hash"
}

function Add-FluoCrateNotice {
    param(
        [Parameter(Mandatory)][Text.StringBuilder]$Buffer,
        [Parameter(Mandatory)]$Package
    )
    $id="$($Package.name) $($Package.version)"
    [void]$Buffer.AppendLine("$id $($Package.license)")
    $folder=Split-Path -LiteralPath $Package.manifest_path
    $licenses='^(?:unlicense|copying|licen[cs]e(?:[-_.](?:mit0?|apache(?:-2\.0)?|bsd(?:-3-clause)?|zlib|0bsd|cc0|libm-mit|unicode|third-party))?)(?:\.(?:md|txt))?$'
    $supplements='^(?:copyright|notice|license\.spdx)(?:\.(?:md|txt))?$'
    $found=$false
    foreach ($file in Get-ChildItem -LiteralPath $folder -File | Sort-Object Name -Culture 'en-US' -CaseSensitive) {
        $license=$file.Name -match $licenses
        if (!$license -and $file.Name -notmatch $supplements) {continue}
        if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) {throw "Unexpected link for $id"}
        $body=[IO.File]::ReadAllText($file.FullName)
        if ([string]::IsNullOrWhiteSpace($body)) {continue}
        if ($license) {$found=$true}
        [void]$Buffer.AppendLine($file.Name)
        [void]$Buffer.AppendLine($body)
    }
    if ($Package.name -ceq 'regex-syntax') {
        # Generated Unicode data has its own notice in addition to the crate license.
        # Read only this path, without following a junction or packing unrelated files.
        $relative='src/unicode_tables/LICENSE-UNICODE'
        $path=$folder
        foreach ($part in $relative.Split('/')) {
            $path=Join-Path $path $part
            if (!(Test-Path -LiteralPath $path)) {throw "Missing license text for $id ($relative)"}
            if ([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint) {throw "Unexpected link for $id"}
        }
        $body=[IO.File]::ReadAllText($path)
        if ([string]::IsNullOrWhiteSpace($body)) {throw "Missing license text for $id ($relative)"}
        [void]$Buffer.AppendLine($relative)
        [void]$Buffer.AppendLine($body)
    }
    if ($found) {return}
    $name=Get-FluoCrateSupplement $id
    if (!$name) {throw "Missing license text for $id"}
    $body=[IO.File]::ReadAllText((Join-Path $PSScriptRoot "..\docs\licenses\$name"))
    if ([string]::IsNullOrWhiteSpace($body)) {throw "Missing license text for $id"}
    [void]$Buffer.AppendLine($body)
}

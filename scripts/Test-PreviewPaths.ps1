#Requires -Version 7.3
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'PreviewPaths.ps1')
$temp=[IO.Directory]::CreateTempSubdirectory('FluoPaths-')
$file=Join-Path $temp.FullName 'sample.bin'
$sep=[char]31
$oldEncoded=$env:CARGO_ENCODED_RUSTFLAGS
$oldPlain=$env:RUSTFLAGS
$oldCargo=$env:CARGO_HOME
try {
    $env:CARGO_HOME=Join-Path $temp.FullName 'Rust packages 旅'
    $env:RUSTFLAGS='-C   opt-level=2'
    $env:CARGO_ENCODED_RUSTFLAGS=$null
    $flags=(Get-FluoReleaseFlags) -split $sep
    if($flags[0] -ne '-C' -or $flags[1] -ne 'opt-level=2' -or
       "--remap-path-prefix=$env:CARGO_HOME=/cargo" -notin $flags) {throw 'Flag splitting or path with spaces'}
    $env:CARGO_ENCODED_RUSTFLAGS="-C$($sep)link-arg=has spaces"
    $flags=(Get-FluoReleaseFlags) -split $sep
    if($flags[1] -ne 'link-arg=has spaces' -or 'opt-level=2' -in $flags) {throw 'Encoded flags lost precedence'}

    foreach($encoding in [Text.Encoding]::UTF8,[Text.Encoding]::Unicode) {
        foreach($prefix in $env:CARGO_HOME, $env:USERPROFILE.Replace('\','/'), (Split-Path -Parent $PSScriptRoot)) {
            foreach($offset in 0,1) {
                $bytes=$encoding.GetBytes("$prefix\file.rs")
                [IO.File]::WriteAllBytes($file,([byte[]]::new($offset)+$bytes))
                $refused=$false
                try { Assert-FluoBinaryPaths -Path $file }
                catch { $refused=$_.Exception.Message -like 'Local build path*' }
                if(!$refused) {throw "Missed a local path at offset $offset"}
            }
        }
    }
    [IO.File]::WriteAllText($file,'/cargo/registry/src/demo.rs /fluo/crates/desktop/src/main.rs')
    Assert-FluoBinaryPaths -Path $file
    'Verified flag precedence, intact arguments, 12 path leaks and neutral paths'
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS=$oldEncoded
    $env:RUSTFLAGS=$oldPlain
    $env:CARGO_HOME=$oldCargo
    [IO.File]::Delete($file)
    $temp.Delete()
}

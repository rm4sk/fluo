# Windows build paths shared by the compiler, package checks and transition inventory.
function Get-FluoPreviewFiles {
    'Fluo.exe','WebView2Loader.dll','README.md','LICENSE','NOTICES.txt',
    'Upscaler/Fluo.Upscaler.exe','Upscaler/FSR_LICENSE.txt','Upscaler/ANIME4K_LICENSE.txt','Upscaler/UPSCALER_IPC.md'
}

function Assert-FluoBinaryMetadata([string]$Name, [string]$Path, [string]$Version) {
    $info=[Diagnostics.FileVersionInfo]::GetVersionInfo($Path)
    $current=$info.ProductVersion -ceq $Version -and $info.FileVersion -ceq $Version
    $expectedProduct=if ($Version -match '-dev\.\d+$') {'Fluo Preview'} else {'Fluo'}
    $matchesRole=switch -CaseSensitive ($Name) {
        'Fluo.exe' { $current -and $info.ProductName -ceq $expectedProduct }
        'Upscaler/Fluo.Upscaler.exe' { $current -and $info.OriginalFilename -ceq 'Fluo.Upscaler.exe' }
        'WebView2Loader.dll' { $info.OriginalFilename -ieq 'WebView2Loader.dll' }
        default { $false }
    }
    if (!$matchesRole) {
        throw "Unexpected binary metadata for $Name in package $Version"
    }
}

function Get-FluoBuildRoots {
    $project=Split-Path -Parent $PSScriptRoot
    $roots=[ordered]@{
        '/home'=$env:USERPROFILE
        '/cargo'=($env:CARGO_HOME ?? (Join-Path $HOME '.cargo'))
        '/rustup'=($env:RUSTUP_HOME ?? (Join-Path $HOME '.rustup'))
        '/fluo'=$project
        '/target'=($env:CARGO_TARGET_DIR ?? (Join-Path $project 'target'))
    }
    foreach($pair in $roots.GetEnumerator()) {
        if (!$pair.Value) {continue}
        $path=[IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($pair.Value,$project))
        if($path -eq [IO.Path]::GetPathRoot($path)) {continue}
        [pscustomobject]@{Path=$path; Label=$pair.Key}
    }
}

function Get-FluoReleaseFlags {
    $sep=[char]31
    # Cargo gives its encoded environment variable priority. Keep each argument intact.
    $flags=if ($null -ne $env:CARGO_ENCODED_RUSTFLAGS) {
        $env:CARGO_ENCODED_RUSTFLAGS -split $sep
    } else {
        ($env:RUSTFLAGS ?? $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS ?? $env:CARGO_BUILD_RUSTFLAGS) -split ' +'
    }
    $argsList=@($flags | Where-Object { $_ -ne '' })
    # rustc applies the last matching prefix, so put nested directories last.
    foreach($root in (Get-FluoBuildRoots | Sort-Object { $_.Path.Length })) {
        foreach($from in $root.Path,$root.Path.Replace('\','/')) {
            $argsList+="--remap-path-prefix=$from=$($root.Label)"
        }
    }
    $argsList -join $sep
}

function Assert-FluoBinaryPaths {
    param([Parameter(Mandatory)][string]$Path)
    # A byte-preserving view catches UTF-16 at either alignment, even inside opaque PE sections.
    $binary=[Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($Path))
    foreach($root in Get-FluoBuildRoots) {
        foreach($prefix in $root.Path,$root.Path.Replace('\','/')) {
            foreach($encoding in [Text.Encoding]::UTF8,[Text.Encoding]::Unicode) {
                $pattern=[Text.Encoding]::Latin1.GetString($encoding.GetBytes($prefix))
                if ($binary.Contains($pattern,[StringComparison]::OrdinalIgnoreCase)) {
                    throw "Local build path in $([IO.Path]::GetFileName($Path)) ($($root.Label)). Run build-preview.ps1 before packaging."
                }
            }
        }
    }
}

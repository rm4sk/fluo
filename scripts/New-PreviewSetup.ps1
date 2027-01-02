#Requires -Version 7.3
param(
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory)][string]$Compiler,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [switch]$TestBuild
)
$ErrorActionPreference='Stop'
$iscc=(Resolve-Path -LiteralPath $Compiler).Path
$out=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$temp=[IO.Directory]::CreateTempSubdirectory('FluoSetup-')
$payload=Join-Path $temp.FullName 'payload'
$package=$null
$name=$null
try {
    $package=& (Join-Path $PSScriptRoot 'Test-PreviewPackage.ps1') -Archive $Archive -ExtractTo $payload
    $suffix=if($TestBuild){'Lab'}else{'Setup'}
    if ($package.Stable) {
        $name="Fluo-$($package.Version)-$suffix"
        $flags=@('/Qp',"/O$($temp.FullName)","/DPayloadDir=$payload","/DAppVersion=$($package.Version)","/DOutputName=$name")
        $script=Join-Path (Split-Path -Parent $PSScriptRoot) 'installer\Fluo.iss'
    } else {
        [IO.File]::WriteAllText((Join-Path $payload 'FluoPreview.build'),$package.Number)
        $name="Fluo-Rust-Preview-$($package.Number)-$suffix"
        $flags=@('/Qp',"/O$($temp.FullName)","/DPayloadDir=$payload","/DPreviewVersion=$($package.Version)",
            "/DPreviewNumber=$($package.Number)","/DOutputName=$name")
        $script=Join-Path (Split-Path -Parent $PSScriptRoot) 'installer\FluoPreview.iss'
    }
    $target=Join-Path $out "$name.exe"
    if (Test-Path -LiteralPath $target) {throw "Setup already exists at $target"}
    if ($TestBuild) {
        # A lab uninstaller must never share its application ID with a registered copy.
        $flags+='/DLabBuild'
        $flags+="/DLabId=$([guid]::NewGuid().ToString('N'))"
    }
    $messages=& $iscc @flags $script 2>&1
    if ($LASTEXITCODE) {throw "ISCC failed ($LASTEXITCODE) $($messages -join ' ')"}
    [void][IO.Directory]::CreateDirectory($out)
    [IO.File]::Copy((Join-Path $temp.FullName "$name.exe"),$target,$false)
    Get-Item -LiteralPath $target
} finally {
    # Never recursively clean an output directory or an arbitrary input path.
    if($package) {
        $buildFile=Join-Path $payload 'FluoPreview.build'
        if (Test-Path -LiteralPath $buildFile) { [IO.File]::Delete($buildFile) }
        foreach ($item in $package.Paths) { [IO.File]::Delete((Join-Path $payload $item)) }
        [IO.Directory]::Delete((Join-Path $payload 'Upscaler'))
        [IO.Directory]::Delete($payload)
    }
    if ($name) {
        $built=Join-Path $temp.FullName "$name.exe"
        if (Test-Path -LiteralPath $built) { [IO.File]::Delete($built) }
    }
    $temp.Delete()
}

#Requires -Version 7.3
# Optional bootstrap for the standalone compiler, without system installation.
param([Parameter(Mandatory)][string]$Destination)
$ErrorActionPreference='Stop'
$root=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
if(Test-Path -LiteralPath $root){throw 'Use a new compiler directory'}
[void][IO.Directory]::CreateDirectory($root)
$archive=Join-Path $root 'tools.innosetup.6.7.3.nupkg'
$hash='F780898E402FF80612CC8D9FCB8C6E02932BD1CB4C900FFDAA31F9341CFB49F4'
Invoke-WebRequest -Uri 'https://api.nuget.org/v3-flatcontainer/tools.innosetup/6.7.3/tools.innosetup.6.7.3.nupkg' -OutFile $archive
if((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $hash){throw 'Unexpected compiler package'}
[IO.Compression.ZipFile]::ExtractToDirectory($archive,$root)
$exe=Join-Path $root 'tools\ISCC.exe'
if((Get-AuthenticodeSignature -LiteralPath $exe).Status -ne 'Valid'){throw 'Invalid compiler signature'}
$exe

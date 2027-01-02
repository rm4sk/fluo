#Requires -Version 7.0
# Run only from the isolated temporary directory created by the Rust test.
$ErrorActionPreference='Stop'
$root=(Get-Location).Path
$profile=Join-Path $root 'dpapi-test'
if((Test-Path -LiteralPath $profile) -or !(Test-Path -LiteralPath "$root\from-rust.dat")){throw 'Wrong test path'}
[void][System.Reflection.Assembly]::LoadFrom("$root\reference\Fluo.Core.dll")
[Fluo.Core.AppPaths]::Initialize($profile)
if ([IO.Path]::GetFullPath([Fluo.Core.AppPaths]::DataRoot).TrimEnd('\') -ne $profile) {throw 'Expected isolated test profile'}
Copy-Item -LiteralPath "$root\from-rust.dat" -Destination "$profile\vndb_token.dat"
if([Fluo.Core.Vndb.VndbTokenStore]::Load() -cne 'offline-fixture-rust'){throw 'Fluo.Core could not read Rust fixture'}
[Fluo.Core.Vndb.VndbTokenStore]::Save('offline-fixture-dotnet')
Copy-Item -LiteralPath "$profile\vndb_token.dat" -Destination "$root\from-dotnet.dat"
Copy-Item -LiteralPath "$root\sgdb_key.dat" -Destination "$profile\sgdb_key.dat"
if([Fluo.Core.Media.SgdbKeyStore]::Key -cne 'offline-grid-rust'){throw 'Fluo.Core could not read Rust grid fixture'}
[Fluo.Core.Media.SgdbKeyStore]::Key = 'offline-grid-dotnet'
Copy-Item -LiteralPath "$profile\sgdb_key.dat" -Destination "$root\sgdb_key.dat" -Force

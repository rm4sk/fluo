# Сборка Fluo: публикация self-contained (не требует установленного .NET), portable-архив и установщик.
# Запуск:  powershell -ExecutionPolicy Bypass -File build.ps1 [-DotNet путь\dotnet.exe] [-Iscc путь\ISCC.exe]
param(
    [string]$DotNet = "dotnet",
    [string]$Iscc = "",
    [string]$Version = "1.0.0"
)
$ErrorActionPreference = "Stop"
$src = $PSScriptRoot
$root = Split-Path $src -Parent
$dist = Join-Path $root "dist"
$out = Join-Path $dist "Fluo"
$env:DOTNET_CLI_TELEMETRY_OPTOUT = 1
$env:DOTNET_NOLOGO = 1

if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Force $out | Out-Null

Write-Host "== Публикация Fluo (WPF)" -ForegroundColor Cyan
& $DotNet publish "$src\Fluo.App\Fluo.App.csproj" -c Release -r win-x64 --self-contained true -o $out `
    -p:Version=$Version -p:DebugType=none -p:PublishReadyToRun=true
if ($LASTEXITCODE -ne 0) { throw "publish Fluo.App failed" }

Write-Host "== Публикация Fluo.Upscaler" -ForegroundColor Cyan
& $DotNet publish "$src\Fluo.Upscaler\Fluo.Upscaler.csproj" -c Release -r win-x64 --self-contained true -o (Join-Path $out "Upscaler") `
    -p:Version=$Version -p:DebugType=none -p:PublishReadyToRun=true
if ($LASTEXITCODE -ne 0) { throw "publish Fluo.Upscaler failed" }

Write-Host "== Документация" -ForegroundColor Cyan
Copy-Item "$src\docs\Инструкция.html" $out -Force
Copy-Item "$src\docs\THIRD_PARTY_NOTICES.txt" $out -Force
New-Item -ItemType Directory -Force "$out\Licenses" | Out-Null
Copy-Item "$src\Fluo.Upscaler\Shaders\*LICENSE*.txt" "$out\Licenses" -Force -ErrorAction SilentlyContinue
Copy-Item "$src\README.md" "$out\README.md" -Force
Copy-Item "$src\LICENSE" "$out\LICENSE.txt" -Force

Write-Host "== Portable-архив" -ForegroundColor Cyan
$zip = Join-Path $dist "Fluo-$Version-portable.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
$tmp = Join-Path $dist "_portable\Fluo"
if (Test-Path (Split-Path $tmp)) { Remove-Item (Split-Path $tmp) -Recurse -Force }
New-Item -ItemType Directory -Force $tmp | Out-Null
Copy-Item "$out\*" $tmp -Recurse -Force
Set-Content "$tmp\portable.txt" "Наличие этого файла включает portable-режим: данные хранятся в папке Data рядом с программой." -Encoding UTF8
Compress-Archive -Path $tmp -DestinationPath $zip -CompressionLevel Optimal
Remove-Item (Split-Path $tmp) -Recurse -Force

if ($Iscc -ne "" -and (Test-Path $Iscc)) {
    Write-Host "== Установщик (Inno Setup)" -ForegroundColor Cyan
    & $Iscc "/DAppVersion=$Version" "/DSourceDir=$out" "/DOutDir=$dist" "$src\installer\Fluo.iss"
    if ($LASTEXITCODE -ne 0) { throw "ISCC failed" }
}
Write-Host "Готово: $dist" -ForegroundColor Green

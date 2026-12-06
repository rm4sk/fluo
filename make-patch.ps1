# Собирает маленькое обновление: только файлы, изменившиеся с прошлой версии.
# Запускать ПОСЛЕ build.ps1. База — portable-архив прошлой версии из dist.
#   powershell -ExecutionPolicy Bypass -File make-patch.ps1 -Version 1.2.0 -BaseVersion 1.1.1 -Iscc <путь к ISCC.exe>
# Результат в dist:
#   Fluo-<Version>-update-from-<BaseVersion>.zip — распаковать поверх папки portable-версии
#   (без слова «portable» в имени: встроенная проверка обновлений выбирает zip по этому слову);
#   Fluo-<Version>-Update.exe          — маленький установщик поверх установленной версии.
param(
    [Parameter(Mandatory)] [string]$Version,
    [Parameter(Mandatory)] [string]$BaseVersion,
    [string]$Iscc = ""
)
$ErrorActionPreference = "Stop"
$src  = $PSScriptRoot
$dist = Join-Path (Split-Path $src) "dist"
$new  = Join-Path $dist "Fluo"
$baseZip = Join-Path $dist "Fluo-$BaseVersion-portable.zip"
if (-not (Test-Path $new)) { throw "Нет $new — сначала запустите build.ps1" }
if (-not (Test-Path $baseZip)) { throw "Нет $baseZip — нужна portable-сборка прошлой версии" }

$work = Join-Path $dist "_patch"
if (Test-Path $work) { Remove-Item $work -Recurse -Force }
$baseDir = Join-Path $work "base"
$files   = Join-Path $work "files\Fluo"
Expand-Archive $baseZip $baseDir
$baseRoot = Join-Path $baseDir "Fluo"

Write-Host "== Сравнение с $BaseVersion" -ForegroundColor Cyan
$changed = @()
Get-ChildItem $new -Recurse -File | ForEach-Object {
    $rel = $_.FullName.Substring($new.Length + 1)
    $old = Join-Path $baseRoot $rel
    if (-not (Test-Path $old) -or (Get-FileHash $old).Hash -ne (Get-FileHash $_.FullName).Hash) {
        $dst = Join-Path $files $rel
        New-Item -ItemType Directory -Force (Split-Path $dst) | Out-Null
        Copy-Item $_.FullName $dst
        $changed += $rel
    }
}
$changed | ForEach-Object { "  $_" }
$removed = Get-ChildItem $baseRoot -Recurse -File | ForEach-Object { $_.FullName.Substring($baseRoot.Length + 1) } |
    Where-Object { $_ -ne "portable.txt" -and -not (Test-Path (Join-Path $new $_)) }
if ($removed) { Write-Warning ("Удалены в новой версии (обновление их не удалит):`n  " + ($removed -join "`n  ")) }
if (-not $changed) { throw "Изменённых файлов нет" }

$readme = @"
Обновление Fluo $BaseVersion → $Version (только изменённые файлы)

Portable-версия:
  1. Закройте Fluo (и значок в трее).
  2. Распакуйте этот архив в папку, где лежит папка Fluo (или содержимое папки Fluo — прямо в папку с Fluo.exe), согласитесь на замену файлов.
  Папка Data (библиотека, настройки, скриншоты) не затрагивается.

Установленная версия:
  Запустите Fluo-$Version-Update.exe — он сам найдёт папку программы и заменит файлы.
"@
Set-Content (Join-Path $work "files\Как обновить.txt") $readme -Encoding UTF8

$zip = Join-Path $dist "Fluo-$Version-update-from-$BaseVersion.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path (Join-Path $work "files\*") -DestinationPath $zip -CompressionLevel Optimal
Write-Host "Архив: $zip" -ForegroundColor Green

if ($Iscc -ne "" -and (Test-Path $Iscc)) {
    Write-Host "== Установщик-обновление" -ForegroundColor Cyan
    & $Iscc "/Q" "/DAppVersion=$Version" "/DBaseVersion=$BaseVersion" "/DSourceDir=$files" "/DOutDir=$dist" "$src\installer\FluoUpdate.iss"
    if ($LASTEXITCODE -ne 0) { throw "ISCC failed" }
    Write-Host "Установщик: $(Join-Path $dist "Fluo-$Version-Update.exe")" -ForegroundColor Green
}
Remove-Item $work -Recurse -Force

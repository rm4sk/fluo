using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Windows;
using Fluo.Core;
using Fluo.Core.Updates;

namespace Fluo.App.Services;

/// <summary>
/// Скачивание и установка новой версии. Файлы заменяются только после выхода Fluo:
/// небольшой скрипт PowerShell ждёт завершения процесса, запускает установщик (тихо, в ту же папку)
/// или копирует распакованный portable-архив поверх папки программы (папка Data не трогается),
/// затем при необходимости снова запускает Fluo.
/// </summary>
public static class UpdateInstaller
{
    private static string UpdateDir => Path.Combine(AppPaths.TempDir, "Update");

    /// <summary>Скачанное и подготовленное обновление, ожидающее установки.</summary>
    public static UpdateInfo? Pending { get; private set; }
    private static string? _source;   // Setup.exe или папка с распакованными файлами portable
    private static bool _launched;
    private static Task<bool>? _running;

    /// <summary>Пользователь выбрал «установить при закрытии» для скачанного вручную обновления.</summary>
    public static bool InstallOnExitRequested { get; set; }

    public static bool IsReady => Pending != null && _source != null;

    /// <summary>Скачать и подготовить обновление (повторный вызов во время загрузки ждёт ту же загрузку).</summary>
    public static Task<bool> PrepareAsync(UpdateInfo u, IProgress<double>? progress = null)
    {
        if (IsReady && Pending!.Version == u.Version) return Task.FromResult(true);
        if (_running is { IsCompleted: false }) return _running;
        return _running = PrepareCoreAsync(u, progress);
    }

    private static async Task<bool> PrepareCoreAsync(UpdateInfo u, IProgress<double>? progress)
    {
        var asset = u.PickAsset(AppPaths.IsPortable);
        if (asset == null) { Log.Warn($"Обновление {u.Version}: в релизе нет подходящего файла"); return false; }
        try
        {
            CleanupOld(asset.Name);
            var file = await UpdateService.DownloadAsync(asset, UpdateDir, progress);
            string source;
            if (AppPaths.IsPortable)
            {
                var x = Path.Combine(UpdateDir, "x-" + u.Version.ToString(3));
                await Task.Run(() =>
                {
                    if (Directory.Exists(x)) Directory.Delete(x, true);
                    ZipFile.ExtractToDirectory(file, x);
                });
                // Архив содержит папку Fluo\ с программой
                source = File.Exists(Path.Combine(x, "Fluo", "Fluo.exe")) ? Path.Combine(x, "Fluo") : x;
                if (!File.Exists(Path.Combine(source, "Fluo.exe"))) throw new IOException("В архиве обновления нет Fluo.exe.");
            }
            else source = file;
            _source = source;
            Pending = u;
            Log.Info($"Обновление {u.Version} скачано: {file}");
            return true;
        }
        catch (Exception ex)
        {
            Log.Error("Скачивание обновления", ex);
            throw;
        }
    }

    private static void CleanupOld(string keepName)
    {
        try
        {
            if (!Directory.Exists(UpdateDir)) return;
            foreach (var f in Directory.GetFiles(UpdateDir))
                if (!string.Equals(Path.GetFileName(f), keepName, StringComparison.OrdinalIgnoreCase)) File.Delete(f);
            foreach (var d in Directory.GetDirectories(UpdateDir)) Directory.Delete(d, true);
        }
        catch (Exception ex) { Log.Warn("Очистка старых обновлений: " + ex.Message); }
    }

    /// <summary>Установить сейчас: Fluo закрывается, обновляется и запускается снова.</summary>
    public static void InstallNow()
    {
        if (!IsReady) return;
        if (Launch(relaunch: true)) Application.Current.Shutdown();
    }

    /// <summary>Вызывается при выходе из Fluo: установить подготовленное обновление без повторного запуска.</summary>
    public static void InstallOnExit()
    {
        if (IsReady && !_launched && (InstallOnExitRequested || AppServices.Settings?.Current.AutoInstallUpdates == true)) Launch(relaunch: false);
    }

    private static bool Launch(bool relaunch)
    {
        if (_launched) return true;
        try
        {
            var appDir = AppPaths.AppDir.TrimEnd('\\');
            string mode = AppPaths.IsPortable ? "copy" : (IsPerMachine(appDir) ? "setup-all" : "setup");
            var script = Path.Combine(UpdateDir, "apply.ps1");
            File.WriteAllText(script, Script);
            var psi = new ProcessStartInfo("powershell.exe")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                WorkingDirectory = Path.GetTempPath(),
            };
            foreach (var a in new[] { "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File", script,
                         "-WaitPid", Environment.ProcessId.ToString(), "-Mode", mode, "-Src", _source!.TrimEnd('\\'), "-AppDir", appDir,
                         "-Relaunch", relaunch ? "1" : "0", "-LogFile", Path.Combine(AppPaths.LogsDir, "update.log") })
                psi.ArgumentList.Add(a);
            Process.Start(psi);
            _launched = true;
            Log.Info($"Запущена установка обновления {Pending?.Version} ({mode}, перезапуск: {relaunch})");
            return true;
        }
        catch (Exception ex)
        {
            Log.Error("Запуск установки обновления", ex);
            AppServices.Toasts?.Show("Не удалось установить обновление", ex.Message, ToastKind.Error, seconds: 8);
            return false;
        }
    }

    private static bool IsPerMachine(string appDir)
    {
        foreach (var f in new[] { Environment.SpecialFolder.ProgramFiles, Environment.SpecialFolder.ProgramFilesX86 })
        {
            var pf = Environment.GetFolderPath(f);
            if (!string.IsNullOrEmpty(pf) && appDir.StartsWith(pf.TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase)) return true;
        }
        return false;
    }

    // Только ASCII: Windows PowerShell 5.1 читает файл без BOM в ANSI. Пути приходят параметрами.
    private const string Script = """
param([int]$WaitPid, [string]$Mode, [string]$Src, [string]$AppDir, [string]$Relaunch, [string]$LogFile)
function Write-Log($m) { try { Add-Content -LiteralPath $LogFile -Value ((Get-Date -Format s) + ' ' + $m) -Encoding UTF8 } catch {} }
Write-Log "update: mode=$Mode src=$Src dir=$AppDir"
try { Wait-Process -Id $WaitPid -Timeout 180 -ErrorAction SilentlyContinue } catch {}
Get-Process -Name 'Fluo.Upscaler' -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($AppDir, [StringComparison]::OrdinalIgnoreCase) } | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 800
$ok = $false
try {
  if ($Mode -like 'setup*') {
    $a = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOCANCEL /DIR="' + $AppDir + '"'
    if ($Mode -eq 'setup-all') { $a += ' /ALLUSERS' } else { $a += ' /CURRENTUSER' }
    $p = Start-Process -FilePath $Src -ArgumentList $a -Wait -PassThru
    Write-Log "setup exit code $($p.ExitCode)"
    $ok = ($p.ExitCode -eq 0)
  } else {
    for ($i = 0; $i -lt 3 -and -not $ok; $i++) {
      & robocopy.exe $Src $AppDir /E /IS /IT /R:10 /W:1 /XD Data /NFL /NDL /NJH /NJS /NP | Out-Null
      Write-Log "robocopy exit code $LASTEXITCODE"
      $ok = ($LASTEXITCODE -lt 8)
      if (-not $ok) { Start-Sleep -Seconds 2 }
    }
  }
} catch { Write-Log "error: $_" }
if ($Relaunch -eq '1') {
  $exe = Join-Path $AppDir 'Fluo.exe'
  if (Test-Path -LiteralPath $exe) { Start-Process -FilePath $exe }
}
Write-Log "done ok=$ok"
""";
}

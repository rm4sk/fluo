using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Fluo.Core.Models;
using Fluo.Core.Native;

namespace Fluo.Core.Upscale;

public sealed class UpscalerAlgorithm
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string Description { get; set; } = "";
    public bool Available { get; set; }
}

/// <summary>
/// Управление отдельным процессом Fluo.Upscaler.exe (изоляция ошибок GPU/захвата).
/// Протокол: JSON-строки через stdin/stdout (см. docs/UPSCALER_IPC.md).
/// Процесс помещается в Job Object с KILL_ON_JOB_CLOSE — он не может пережить лаунчер.
/// </summary>
public sealed class UpscalerClient : IDisposable
{
    private Process? _proc;
    private StreamWriter? _stdin;
    private IntPtr _job;
    private readonly object _sync = new();
    private readonly Dictionary<string, TaskCompletionSource<(bool ok, string? error)>> _pendingShots = new(StringComparer.OrdinalIgnoreCase);

    public event Action<JsonObject>? EventReceived;
    public event Action<string>? ProcessExited;

    public List<UpscalerAlgorithm> Algorithms { get; private set; } = new();
    public bool IsAlive => _proc is { HasExited: false };

    public static string MouseRestoreFile => Path.Combine(Path.GetTempPath(), "fluo_mouse_speed.restore");

    /// <summary>Если апскейлер аварийно завершился, не вернув скорость мыши, — возвращаем её.</summary>
    public static void RestoreMouseSpeedIfNeeded()
    {
        try
        {
            // Если апскейлер был убит жёстко, курсор мог остаться ограниченным — снимаем ограничение
            if (Process.GetProcessesByName("Fluo.Upscaler").Length == 0) Win32.ClipCursor(IntPtr.Zero);
            if (!File.Exists(MouseRestoreFile)) return;
            if (Process.GetProcessesByName("Fluo.Upscaler").Length > 0) return;
            if (int.TryParse(File.ReadAllText(MouseRestoreFile).Trim(), out var v) && v >= 1 && v <= 20)
            {
                Win32.SystemParametersInfo(Win32.SPI_SETMOUSESPEED, 0, new IntPtr(v), 2);
                Log.Info($"Скорость мыши восстановлена: {v}");
            }
            File.Delete(MouseRestoreFile);
        }
        catch (Exception ex) { Log.Warn("Восстановление скорости мыши: " + ex.Message); }
    }

    public static bool ExecutableExists => File.Exists(AppPaths.UpscalerExe);

    /// <summary>Запрос списка алгоритмов, реально доступных на этом GPU.</summary>
    public static async Task<List<UpscalerAlgorithm>> QueryAlgorithmsAsync()
    {
        if (!ExecutableExists) return new();
        var psi = new ProcessStartInfo(AppPaths.UpscalerExe, "--list-algorithms")
        {
            UseShellExecute = false, RedirectStandardOutput = true, RedirectStandardError = true, CreateNoWindow = true,
            StandardOutputEncoding = Encoding.UTF8,
        };
        using var p = Process.Start(psi)!;
        var outTask = p.StandardOutput.ReadToEndAsync();
        _ = p.StandardError.ReadToEndAsync();
        var finished = await Task.WhenAny(outTask, Task.Delay(20000)) == outTask;
        if (!finished) { try { p.Kill(); } catch { } return new(); }
        var text = outTask.Result.Trim();
        var start = text.IndexOf('[');
        if (start < 0) return new();
        return JsonSerializer.Deserialize<List<UpscalerAlgorithm>>(text[start..], new JsonSerializerOptions { PropertyNameCaseInsensitive = true }) ?? new();
    }

    public bool EnsureStarted()
    {
        lock (_sync)
        {
            if (IsAlive) return true;
            if (!ExecutableExists) { Log.Warn("Fluo.Upscaler.exe не найден"); return false; }
            try
            {
                var psi = new ProcessStartInfo(AppPaths.UpscalerExe, $"--ipc --parent-pid {Environment.ProcessId} --log \"{Path.Combine(AppPaths.LogsDir, "upscaler.log")}\"")
                {
                    UseShellExecute = false,
                    RedirectStandardInput = true,
                    RedirectStandardOutput = true,
                    RedirectStandardError = true,
                    CreateNoWindow = true,
                    StandardOutputEncoding = Encoding.UTF8,
                    StandardErrorEncoding = Encoding.UTF8,
                    WorkingDirectory = AppPaths.AppDir,
                };
                var p = new Process { StartInfo = psi, EnableRaisingEvents = true };
                p.Start();
                AssignToJob(p);
                _stdin = new StreamWriter(p.StandardInput.BaseStream, new UTF8Encoding(false)) { AutoFlush = true, NewLine = "\n" };
                _proc = p;
                var reader = p.StandardOutput;
                _ = Task.Run(() => ReadLoop(p, reader));
                _ = Task.Run(async () =>
                {
                    try
                    {
                        string? line;
                        while ((line = await p.StandardError.ReadLineAsync()) != null)
                            if (line.Length > 0) Log.Info("[upscaler] " + line);
                    }
                    catch { }
                });
                p.Exited += (_, _) =>
                {
                    var code = 0;
                    try { code = p.ExitCode; } catch { }
                    Log.Info($"Fluo.Upscaler завершился (код {code})");
                    FailPendingShots("Процесс масштабирования завершился");
                    ProcessExited?.Invoke(code == 0 ? "exit" : $"crash:{code}");
                };
                Log.Info($"Fluo.Upscaler запущен (pid {p.Id})");
                return true;
            }
            catch (Exception ex)
            {
                Log.Error("Не удалось запустить Fluo.Upscaler", ex);
                return false;
            }
        }
    }

    private void AssignToJob(Process p)
    {
        try
        {
            if (_job == IntPtr.Zero)
            {
                _job = Win32.CreateJobObject(IntPtr.Zero, null);
                var info = new Win32.JOBOBJECT_EXTENDED_LIMIT_INFORMATION();
                info.BasicLimitInformation.LimitFlags = 0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                Win32.SetInformationJobObject(_job, 9, ref info, Marshal.SizeOf<Win32.JOBOBJECT_EXTENDED_LIMIT_INFORMATION>());
            }
            Win32.AssignProcessToJobObject(_job, p.Handle);
        }
        catch (Exception ex) { Log.Warn("Job object: " + ex.Message); }
    }

    private void ReadLoop(Process p, StreamReader reader)
    {
        try
        {
            string? line;
            while ((line = reader.ReadLine()) != null)
            {
                line = line.Trim();
                if (line.Length == 0 || line[0] != '{') continue;
                JsonObject? obj;
                try { obj = JsonNode.Parse(line) as JsonObject; } catch { continue; }
                if (obj == null) continue;
                var ev = obj["event"]?.GetValue<string>();
                if (ev == "ready")
                {
                    try
                    {
                        Algorithms = obj["algorithms"]?.Deserialize<List<UpscalerAlgorithm>>(new JsonSerializerOptions { PropertyNameCaseInsensitive = true }) ?? Algorithms;
                    }
                    catch { }
                }
                else if (ev == "screenshot")
                {
                    var path = obj["path"]?.GetValue<string>() ?? "";
                    bool ok = obj["ok"]?.GetValue<bool>() ?? false;
                    string? err = obj["error"] is JsonValue ev2 && ev2.TryGetValue<string>(out var es) ? es : null;
                    TaskCompletionSource<(bool, string?)>? tcs;
                    lock (_pendingShots) { _pendingShots.Remove(path, out tcs); }
                    tcs?.TrySetResult((ok, err));
                }
                else if (ev == "log")
                {
                    Log.Info("[upscaler] " + obj["message"]);
                }
                else if (ev == "error")
                {
                    Log.Warn("[upscaler] ошибка: " + obj["message"]);
                }
                try { EventReceived?.Invoke(obj); } catch (Exception ex) { Log.Error("Upscaler event handler", ex); }
            }
        }
        catch (Exception ex) { Log.Warn("Upscaler read loop: " + ex.Message); }
    }

    public bool Send(object command)
    {
        lock (_sync)
        {
            if (!IsAlive || _stdin == null) return false;
            try
            {
                _stdin.WriteLine(JsonSerializer.Serialize(command));
                return true;
            }
            catch (Exception ex)
            {
                Log.Warn("Upscaler send: " + ex.Message);
                return false;
            }
        }
    }

    public bool Start(IntPtr hwnd, UpscaleSettings s, IEnumerable<int> friendlyPids)
    {
        if (!EnsureStarted()) return false;
        return Send(new
        {
            cmd = "start",
            hwnd = hwnd.ToInt64(),
            algorithm = s.Algorithm,
            sharpness = s.Sharpness,
            scaleMode = s.ScaleMode,
            targetWidth = s.TargetWidth,
            targetHeight = s.TargetHeight,
            captureMethod = s.CaptureMethod,
            drawCursor = s.DrawCursor,
            cursorCapture = s.CursorCapture,
            adjustCursorSpeed = s.AdjustCursorSpeed,
            vsync = s.VSync,
            friendlyPids = friendlyPids.ToArray(),
        });
    }

    public bool Update(UpscaleSettings s) => Send(new
    {
        cmd = "update", algorithm = s.Algorithm, sharpness = s.Sharpness, scaleMode = s.ScaleMode,
        targetWidth = s.TargetWidth, targetHeight = s.TargetHeight,
    });

    public bool Stop() => Send(new { cmd = "stop" });

    public bool SetExclusionRects(IEnumerable<(int x, int y, int w, int h)> rects) =>
        Send(new { cmd = "setExclusionRects", rects = rects.Select(r => new { r.x, r.y, r.w, r.h }).ToArray() });

    public async Task<(bool ok, string? error)> ScreenshotAsync(string path, TimeSpan timeout)
    {
        var tcs = new TaskCompletionSource<(bool, string?)>(TaskCreationOptions.RunContinuationsAsynchronously);
        lock (_pendingShots) _pendingShots[path] = tcs;
        if (!Send(new { cmd = "screenshot", path }))
        {
            lock (_pendingShots) _pendingShots.Remove(path);
            return (false, "Процесс масштабирования не запущен");
        }
        var done = await Task.WhenAny(tcs.Task, Task.Delay(timeout));
        if (done != tcs.Task)
        {
            lock (_pendingShots) _pendingShots.Remove(path);
            return (false, "Таймаут");
        }
        return tcs.Task.Result;
    }

    private void FailPendingShots(string reason)
    {
        List<TaskCompletionSource<(bool, string?)>> list;
        lock (_pendingShots) { list = _pendingShots.Values.ToList(); _pendingShots.Clear(); }
        foreach (var t in list) t.TrySetResult((false, reason));
    }

    /// <summary>Корректное завершение процесса апскейлера (quit → ожидание → принудительно).</summary>
    public void Shutdown()
    {
        Process? p;
        lock (_sync) p = _proc;
        if (p == null) return;
        try
        {
            if (!p.HasExited)
            {
                Send(new { cmd = "quit" });
                try { _stdin?.Close(); } catch { }
                if (!p.WaitForExit(2000)) { p.Kill(); p.WaitForExit(1000); }
            }
        }
        catch (Exception ex) { Log.Warn("Upscaler shutdown: " + ex.Message); }
        finally
        {
            lock (_sync) { _proc = null; _stdin = null; }
            p.Dispose();
        }
    }

    public void Dispose()
    {
        Shutdown();
        if (_job != IntPtr.Zero) { Win32.CloseHandle(_job); _job = IntPtr.Zero; }
    }
}

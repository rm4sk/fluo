using System.Collections.Concurrent;
using System.Text;

namespace Fluo.Core;

/// <summary>Простой потокобезопасный файловый лог (Logs\fluo-YYYYMMDD.log), хранится 14 дней.</summary>
public static class Log
{
    private static readonly object Sync = new();
    private static string? _file;

    public static void Init()
    {
        try
        {
            _file = Path.Combine(AppPaths.LogsDir, $"fluo-{DateTime.Now:yyyyMMdd}.log");
            foreach (var f in Directory.EnumerateFiles(AppPaths.LogsDir, "fluo-*.log"))
                if (File.GetLastWriteTime(f) < DateTime.Now.AddDays(-14)) File.Delete(f);
        }
        catch { /* лог не должен ронять приложение */ }
    }

    public static void Info(string msg) => Write("INFO", msg);
    public static void Warn(string msg) => Write("WARN", msg);
    public static void Error(string msg, Exception? ex = null) => Write("ERROR", ex == null ? msg : $"{msg}: {ex}");

    private static void Write(string level, string msg)
    {
        if (_file == null) return;
        var line = $"{DateTime.Now:HH:mm:ss.fff} [{level}] {msg}{Environment.NewLine}";
        lock (Sync)
        {
            try { File.AppendAllText(_file, line, Encoding.UTF8); } catch { }
        }
        System.Diagnostics.Debug.Write(line);
    }
}

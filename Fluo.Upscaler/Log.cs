using System.Text;

namespace Fluo.Upscaler;

// Logging never goes to stdout (reserved for JSON events). In IPC mode stderr is not used either,
// because a parent that does not drain stderr could block us; logs go to the --log file only.
internal static class Log
{
    private static readonly object _lock = new();
    private static StreamWriter? _file;
    public static bool UseStderr { get; set; } = true;

    public static void OpenFile(string path)
    {
        try
        {
            var dir = Path.GetDirectoryName(Path.GetFullPath(path));
            if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
            var fs = new FileStream(path, FileMode.Append, FileAccess.Write, FileShare.ReadWrite | FileShare.Delete);
            _file = new StreamWriter(fs, new UTF8Encoding(false)) { AutoFlush = true };
        }
        catch { _file = null; }
    }

    public static void Info(string msg) => Write("INFO", msg);
    public static void Warn(string msg) => Write("WARN", msg);
    public static void Error(string msg) => Write("ERROR", msg);

    private static void Write(string level, string msg)
    {
        var line = $"{DateTime.Now:HH:mm:ss.fff} [{level}] {msg}";
        lock (_lock)
        {
            try { _file?.WriteLine(line); } catch { }
            if (UseStderr) { try { Console.Error.WriteLine(line); } catch { } }
        }
    }

    public static void Close()
    {
        lock (_lock) { try { _file?.Dispose(); } catch { } _file = null; }
    }
}

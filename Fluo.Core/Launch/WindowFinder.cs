using Fluo.Core.Native;

namespace Fluo.Core.Launch;

public sealed class WindowInfo
{
    public IntPtr Handle { get; init; }
    public uint Pid { get; init; }
    public string Title { get; init; } = "";
    public string ClassName { get; init; } = "";
    public string ProcessName { get; init; } = "";
    public Win32.RECT Rect { get; init; }
    public bool IsForeground { get; init; }
    public bool IsMinimized { get; init; }
    public override string ToString() => $"{Title} — {ProcessName} ({Rect.Width}×{Rect.Height})";
    public string Display => $"{(string.IsNullOrWhiteSpace(Title) ? "(без заголовка)" : Title)}";
    public string Details => $"{ProcessName} · PID {Pid} · {Rect.Width}×{Rect.Height}{(IsMinimized ? " · свёрнуто" : "")}";
}

/// <summary>Поиск «настоящего» игрового окна среди окон процессов игры.</summary>
public static class WindowFinder
{
    private static readonly HashSet<string> IgnoredClasses = new(StringComparer.OrdinalIgnoreCase)
    {
        "IME", "MSCTFIME UI", "Default IME", "tooltips_class32", "#32768", "ConsoleWindowClass", "CicMarshalWndClass",
        "SysShadow", "Shell_TrayWnd", "Progman", "WorkerW", "NotifyIconOverflowWindow", "OleMainThreadWndClass",
        "UnityWndClass_Helper", "GDI+ Hook Window Class", "CSpNotify Notify Window",
    };

    public static List<WindowInfo> EnumerateTopLevel(Func<uint, bool>? pidFilter = null, bool includeMinimized = true)
    {
        var list = new List<WindowInfo>();
        var fg = Win32.GetForegroundWindow();
        var self = (uint)Environment.ProcessId;
        Win32.EnumWindows((h, _) =>
        {
            try
            {
                if (!Win32.IsWindowVisible(h) || Win32.IsCloaked(h)) return true;
                var pid = Win32.PidOf(h);
                if (pid == self) return true;
                if (pidFilter != null && !pidFilter(pid)) return true;
                var cls = Win32.GetClass(h);
                if (IgnoredClasses.Contains(cls)) return true;
                var ex = Win32.ExStyle(h);
                bool minimized = Win32.IsIconic(h);
                if (minimized && !includeMinimized) return true;
                Win32.GetWindowRect(h, out var r);
                if (!minimized && (r.Width < 120 || r.Height < 90)) return true;
                if ((ex & Win32.WS_EX_TOOLWINDOW) != 0 && (ex & Win32.WS_EX_APPWINDOW) == 0 && pidFilter == null) return true;
                string procName = "";
                try { procName = Path.GetFileName(Win32.GetProcessPath(pid) ?? ""); } catch { }
                list.Add(new WindowInfo
                {
                    Handle = h, Pid = pid, Title = Win32.GetText(h), ClassName = cls, ProcessName = procName,
                    Rect = r, IsForeground = h == fg, IsMinimized = minimized,
                });
            }
            catch { }
            return true;
        }, IntPtr.Zero);
        return list;
    }

    /// <summary>Выбор основного окна игры среди окон её процессов. Возвращает null, если подходящих окон нет.</summary>
    public static WindowInfo? FindGameWindow(HashSet<uint> gamePids, IntPtr previous)
    {
        if (gamePids.Count == 0) return null;
        var wins = EnumerateTopLevel(pid => gamePids.Contains(pid));
        if (wins.Count == 0) return null;

        // Предыдущее окно ещё живо и видимо — оставляем его (стабильность при смене заголовка)
        var prev = wins.FirstOrDefault(w => w.Handle == previous);
        if (prev != null) return prev;

        WindowInfo? best = null;
        double bestScore = double.MinValue;
        foreach (var w in wins)
        {
            double score = 0;
            var style = Win32.Style(w.Handle);
            var ex = Win32.ExStyle(w.Handle);
            if (!w.IsMinimized) score += Math.Min(w.Rect.Width * (double)w.Rect.Height, 4_000_000) / 40_000.0; // до 100
            if (w.IsForeground) score += 40;
            if ((style & Win32.WS_CAPTION) == Win32.WS_CAPTION) score += 15;
            if (!string.IsNullOrWhiteSpace(w.Title)) score += 10;
            if ((ex & Win32.WS_EX_TOOLWINDOW) != 0) score -= 60;
            if (Win32.GetWindow(w.Handle, Win32.GW_OWNER) != IntPtr.Zero) score -= 30; // диалоги / owned-окна
            var t = w.Title.ToLowerInvariant();
            if (t.Contains("config") || t.Contains("setting") || t.Contains("настрой") || t.Contains("設定")) score -= 25;
            if (score > bestScore) { bestScore = score; best = w; }
        }
        return best;
    }
}

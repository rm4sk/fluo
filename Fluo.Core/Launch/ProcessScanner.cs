using System.Runtime.InteropServices;
using Fluo.Core.Native;

namespace Fluo.Core.Launch;

public readonly record struct ProcInfo(uint Pid, uint ParentPid, string ExeName);

/// <summary>Снимки списка процессов (Toolhelp32) и кэш путей к образам процессов.</summary>
public sealed class ProcessScanner
{
    // pid → (creationTime, path); creationTime защищает от повторного использования PID
    private readonly Dictionary<uint, (long created, string? path)> _paths = new();

    public static List<ProcInfo> Snapshot()
    {
        var list = new List<ProcInfo>(256);
        var snap = Win32.CreateToolhelp32Snapshot(Win32.TH32CS_SNAPPROCESS, 0);
        if (snap == IntPtr.Zero || snap == new IntPtr(-1)) return list;
        try
        {
            var pe = new Win32.PROCESSENTRY32W { dwSize = (uint)Marshal.SizeOf<Win32.PROCESSENTRY32W>() };
            if (!Win32.Process32FirstW(snap, ref pe)) return list;
            do list.Add(new ProcInfo(pe.th32ProcessID, pe.th32ParentProcessID, pe.szExeFile));
            while (Win32.Process32NextW(snap, ref pe));
        }
        finally { Win32.CloseHandle(snap); }
        return list;
    }

    public string? PathOf(uint pid)
    {
        var created = Win32.GetProcessCreationTime(pid);
        if (_paths.TryGetValue(pid, out var c) && c.created == created) return c.path;
        var p = Win32.GetProcessPath(pid);
        _paths[pid] = (created, p);
        return p;
    }

    public void Prune(IEnumerable<ProcInfo> alive)
    {
        var set = alive.Select(a => a.Pid).ToHashSet();
        foreach (var k in _paths.Keys.Where(k => !set.Contains(k)).ToList()) _paths.Remove(k);
    }

    /// <summary>
    /// Процессы игры: потомки запущенного процесса (включая уже завершившихся «промежуточных» родителей)
    /// + любые процессы, чей exe находится внутри папки игры + процессы с дополнительными именами.
    /// </summary>
    public HashSet<uint> FindGameProcesses(HashSet<uint> knownPids, string gameFolder, IReadOnlyCollection<string> extraNames)
    {
        var snap = Snapshot();
        Prune(snap);
        var self = (uint)Environment.ProcessId;
        var result = new HashSet<uint>();
        var folder = Path.GetFullPath(gameFolder).TrimEnd('\\') + "\\";

        foreach (var p in snap)
        {
            if (p.Pid == 0 || p.Pid == 4 || p.Pid == self) continue;
            if (knownPids.Contains(p.Pid)) { result.Add(p.Pid); continue; }
            if (extraNames.Count > 0 && extraNames.Contains(p.ExeName, StringComparer.OrdinalIgnoreCase)) { result.Add(p.Pid); continue; }
            if (!p.ExeName.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) continue;
            var path = PathOf(p.Pid);
            if (path != null && path.StartsWith(folder, StringComparison.OrdinalIgnoreCase) &&
                !path.EndsWith("Fluo.Upscaler.exe", StringComparison.OrdinalIgnoreCase))
                result.Add(p.Pid);
        }
        // Потомки уже найденных процессов (лаунчер → игра, игра → дочерний рендер-процесс)
        bool added;
        do
        {
            added = false;
            foreach (var p in snap)
                if (!result.Contains(p.Pid) && p.Pid != self && (result.Contains(p.ParentPid) || knownPids.Contains(p.ParentPid)) && IsRelevantChild(p))
                {
                    result.Add(p.Pid);
                    added = true;
                }
        } while (added);
        return result;
    }

    private static bool IsRelevantChild(ProcInfo p)
    {
        // Системные вспомогательные процессы не считаем частью игры
        var n = p.ExeName.ToLowerInvariant();
        return n is not ("conhost.exe" or "werfault.exe" or "explorer.exe" or "cmd.exe" or "dllhost.exe" or "fluo.upscaler.exe");
    }
}

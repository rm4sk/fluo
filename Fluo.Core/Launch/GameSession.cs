using System.Diagnostics;
using Fluo.Core.Models;
using Fluo.Core.Native;

namespace Fluo.Core.Launch;

public sealed class GameLaunchException : Exception
{
    public GameLaunchException(string message, Exception? inner = null) : base(message, inner) { }
}

public enum CloseResult { Exited, StillRunning, NoWindow }

/// <summary>
/// Одна запущенная игра: отслеживание процессов, учёт времени, определение окна, управление окном.
/// Время накапливается по тикам (Stopwatch) только пока жив хотя бы один процесс игры —
/// каждая секунда учитывается ровно один раз, повторные проверки не приводят к двойному учёту.
/// </summary>
public sealed class GameSession : IDisposable
{
    private readonly ProcessScanner _scanner = new();
    private readonly Dictionary<uint, DateTime> _known = new(); // pid → когда видели в последний раз
    private readonly Stopwatch _sw = Stopwatch.StartNew();
    private readonly object _sync = new();
    private Timer? _timer;
    private TimeSpan _lastTick;
    private DateTime _lastAliveUtc = DateTime.UtcNow;
    private DateTime _lastHeartbeatUtc = DateTime.UtcNow;
    private double _duration;
    private long _charsRead;
    private long _linesRead;
    private bool _ended;
    private bool _ticking;

    public Game Game { get; }
    public long SessionId { get; }
    public DateTime StartedUtc { get; }
    public long DurationSeconds => (long)_duration;
    public long CharsRead => Interlocked.Read(ref _charsRead);
    public long LinesRead => Interlocked.Read(ref _linesRead);
    public int CharsPerHour => DurationSeconds >= 10 && CharsRead > 0 ? (int)Math.Round(CharsRead * 3600.0 / DurationSeconds) : 0;
    public IntPtr GameWindow { get; private set; }
    public bool ManualWindow { get; private set; }
    public HashSet<uint> CurrentPids { get; private set; } = new();
    public bool HasEverHadProcess { get; private set; }
    public DateTime? WindowSearchStartedUtc { get; } = DateTime.UtcNow;

    // Параметры учёта
    public bool CountOnlyWhenForeground { get; set; }
    public bool UseReadingMode { get; set; }
    public int ReadingAfkSeconds { get; set; } = 60;
    public int GraceSeconds { get; set; } = 6;
    /// <summary>Сколько ждать появления первого процесса игры (запуск через Steam может занять дольше: клиент стартует и проверяет игру).</summary>
    public int StartupGraceSeconds { get; set; } = 20;
    /// <summary>Через сколько секунд без ввода (клавиатура, клики, колесо, геймпад) время перестаёт идти. 0 — не учитывать простой.</summary>
    public int IdleThresholdSeconds { get; set; } = 180;

    /// <summary>Почему время сейчас не идёт (null — идёт).</summary>
    public string? PauseReason { get; private set; }

    private DateTime _lastActivitySeen;
    private double _countedSinceActivity; // засчитано с последнего ввода — снимается, если простой превысил порог
    private bool _idle;

    private bool _hasReadingActivity;
    private DateTime _lastReadingUtc;
    private double _countedSinceReading;
    private bool _readingIdle;
    private bool _useExplicitExStaticTime;

    /// <summary>Сохранение длительности и прогресса чтения (sessionId, seconds, charsRead, linesRead) — вызывается каждые ~15 с.</summary>
    public Action<long, long, long, long>? Heartbeat { get; set; }
    public event Action<GameSession>? WindowChanged;
    public event Action<GameSession>? Ended;
    public event Action<GameSession>? Ticked;

    private readonly IReadOnlyCollection<string> _extraNames;

    public GameSession(Game game, long sessionId, DateTime startedUtc, long alreadyCounted, IEnumerable<uint> initialPids, long alreadyChars = 0, long alreadyLines = 0)
    {
        Game = game;
        SessionId = sessionId;
        StartedUtc = startedUtc;
        _duration = alreadyCounted;
        _charsRead = alreadyChars;
        _linesRead = alreadyLines;
        if (alreadyChars > 0) { _hasReadingActivity = true; _lastReadingUtc = DateTime.UtcNow; }
        foreach (var p in initialPids) _known[p] = DateTime.UtcNow;
        _extraNames = (game.ExtraProcessNames ?? "")
            .Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
            .Select(n => n.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? n : n + ".exe").ToList();
    }

    /// <summary>Записать новую строку текста или пакет ExStatic для текущей сессии.</summary>
    public void RecordReading(long chars, long lines, double? explicitSeconds = null, bool isAbsoluteTotal = false)
    {
        lock (_sync)
        {
            if (_ended) return;
            if (isAbsoluteTotal)
            {
                if (chars > _charsRead) _charsRead = chars;
                if (lines > 0) _linesRead += lines;
            }
            else
            {
                if (chars > 0) _charsRead += chars;
                if (lines > 0) _linesRead += lines;
            }

            _hasReadingActivity = true;
            _lastReadingUtc = DateTime.UtcNow;
            _countedSinceReading = 0;
            if (_readingIdle)
            {
                _readingIdle = false;
                Log.Info($"«{Game.Title}»: поступил новый текст — учёт чтения продолжен");
            }

            if (UseReadingMode && explicitSeconds is double sec && sec > 0 && sec <= 3600)
            {
                _useExplicitExStaticTime = true;
                _duration += sec;
            }
        }
    }

    /// <summary>Запуск процесса игры. Возвращает PID (или 0, если оболочка не вернула процесс).</summary>
    public static uint LaunchProcess(Game g, LocaleToolPaths? localeTools = null)
    {
        var exe = g.ResolveExe();
        if (string.IsNullOrWhiteSpace(exe))
            throw new GameLaunchException("Не указан исполняемый файл игры. Откройте «Настройки запуска».");
        if (!File.Exists(exe))
            throw new GameLaunchException($"Исполняемый файл не найден:\n{exe}\n\nВозможно, игра перемещена или удалена. Укажите новый путь в настройках запуска.");
        var wd = g.ResolveWorkingDir();
        if (!Directory.Exists(wd)) wd = Path.GetDirectoryName(exe)!;

        var psi = new ProcessStartInfo { WorkingDirectory = wd };
        if (g.LocaleMethod != LocaleMethod.Off)
        {
            // Эмуляция локали: игра запускается через LEProc / LRProc / ntleas; процесс игры находится сканером по папке
            var spec = LocaleEmulation.Get(g.Locale);
            if (!string.IsNullOrWhiteSpace(g.WrapperPath))
                Log.Warn($"«{g.Title}»: включена эмуляция локали — программа-обёртка {g.WrapperPath} не используется");
            var l = LocaleEmulation.Build(g.LocaleMethod, spec, exe, g.LaunchArgs, localeTools ?? new LocaleToolPaths());
            psi.FileName = l.FileName;
            psi.Arguments = l.Arguments;
            psi.UseShellExecute = true; // LEProc/LRProc сами могут запросить повышение прав
            Log.Info($"«{g.Title}»: запуск с локалью {spec.Culture} через {l.ToolName}: {l.FileName} {l.Arguments}");
        }
        else if (!string.IsNullOrWhiteSpace(g.WrapperPath))
        {
            if (!File.Exists(g.WrapperPath)) throw new GameLaunchException($"Программа-обёртка не найдена:\n{g.WrapperPath}");
            psi.FileName = g.WrapperPath;
            var wa = string.IsNullOrWhiteSpace(g.WrapperArgs) ? "\"{exe}\"" : g.WrapperArgs!;
            psi.Arguments = wa.Replace("{exe}", exe).Replace("{args}", g.LaunchArgs ?? "").Trim();
            psi.UseShellExecute = false;
        }
        else
        {
            psi.FileName = exe;
            psi.Arguments = g.LaunchArgs ?? "";
            var ext = Path.GetExtension(exe).ToLowerInvariant();
            psi.UseShellExecute = ext != ".exe" || g.RunAsAdmin;
        }
        if (g.RunAsAdmin) { psi.UseShellExecute = true; psi.Verb = "runas"; }

        try
        {
            using var p = Process.Start(psi);
            return p == null ? 0u : (uint)p.Id;
        }
        catch (System.ComponentModel.Win32Exception ex) when (ex.NativeErrorCode == 1223)
        {
            throw new GameLaunchException("Запуск отменён (запрос прав администратора отклонён).", ex);
        }
        catch (Exception ex)
        {
            throw new GameLaunchException("Не удалось запустить игру: " + ex.Message, ex);
        }
    }

    public void StartTracking()
    {
        InputActivityMonitor.Instance.Acquire();
        _lastActivitySeen = InputActivityMonitor.Instance.LastActivityUtc;
        _lastTick = _sw.Elapsed;
        _timer = new Timer(_ => Tick(), null, 500, 1000);
    }

    private void Tick()
    {
        lock (_sync)
        {
            if (_ended || _ticking) return;
            _ticking = true;
        }
        try
        {
            var now = DateTime.UtcNow;
            var elapsed = _sw.Elapsed;
            var delta = (elapsed - _lastTick).TotalSeconds;
            _lastTick = elapsed;
            // Большой разрыв (сон/гибернация ПК) не засчитываем
            if (delta > 5 || delta < 0) delta = 0;

            foreach (var k in _known.Where(kv => now - kv.Value > TimeSpan.FromSeconds(15)).Select(kv => kv.Key).ToList())
                _known.Remove(k);
            var pids = _scanner.FindGameProcesses(_known.Keys.ToHashSet(), Game.FolderPath, _extraNames);
            foreach (var p in pids) _known[p] = now;
            CurrentPids = pids;

            if (pids.Count > 0)
            {
                HasEverHadProcess = true;
                _lastAliveUtc = now;
                string? pause = null;
                if (UseReadingMode)
                {
                    if (_useExplicitExStaticTime)
                    {
                        if (ReadingAfkSeconds > 0 && (now - _lastReadingUtc).TotalSeconds >= ReadingAfkSeconds)
                            pause = "пауза чтения";
                    }
                    else if (!_hasReadingActivity)
                    {
                        pause = "ожидание текста";
                    }
                    else if (ReadingAfkSeconds > 0)
                    {
                        if (!_readingIdle && (now - _lastReadingUtc).TotalSeconds >= ReadingAfkSeconds)
                        {
                            _readingIdle = true;
                            _duration = Math.Max(0, _duration - _countedSinceReading);
                            Log.Info($"«{Game.Title}»: нет новых строк {ReadingAfkSeconds} с — пауза чтения, снято {(long)_countedSinceReading} с");
                            _countedSinceReading = 0;
                        }
                        if (_readingIdle) pause = "пауза чтения";
                    }
                    PauseReason = pause;
                    if (pause == null && !_useExplicitExStaticTime)
                    {
                        _duration += delta;
                        _countedSinceReading += delta;
                    }
                }
                else
                {
                    if (CountOnlyWhenForeground)
                    {
                        var fg = Win32.GetForegroundWindow();
                        bool active = fg != IntPtr.Zero && pids.Contains(Win32.PidOf(fg)) && !Win32.IsIconic(fg)
                                      && !(GameWindow != IntPtr.Zero && Win32.IsIconic(GameWindow));
                        if (!active) pause = "окно игры неактивно";
                    }
                    if (IdleThresholdSeconds > 0)
                    {
                        var mon = InputActivityMonitor.Instance;
                        mon.Poll();
                        var last = mon.LastActivityUtc;
                        if (last > _lastActivitySeen)
                        {
                            _lastActivitySeen = last;
                            _countedSinceActivity = 0;
                            if (_idle) { _idle = false; Log.Info($"«{Game.Title}»: активность возобновлена, учёт продолжен"); }
                        }
                        if (!_idle && (now - _lastActivitySeen).TotalSeconds >= IdleThresholdSeconds)
                        {
                            // Порог простоя превышен: время с последнего ввода тоже не засчитываем
                            _idle = true;
                            _duration = Math.Max(0, _duration - _countedSinceActivity);
                            Log.Info($"«{Game.Title}»: простой {IdleThresholdSeconds} с — учёт приостановлен, снято {(long)_countedSinceActivity} с");
                            _countedSinceActivity = 0;
                        }
                        if (_idle) pause ??= "простой";
                    }
                    PauseReason = pause;
                    if (pause == null)
                    {
                        _duration += delta;
                        _countedSinceActivity += delta;
                    }
                }

                // Окно игры: пересоздание окна, смена заголовка, несколько окон
                if (!ManualWindow || !Win32.IsWindow(GameWindow))
                {
                    if (ManualWindow && !Win32.IsWindow(GameWindow)) ManualWindow = false;
                    var w = WindowFinder.FindGameWindow(pids, GameWindow);
                    var h = w?.Handle ?? IntPtr.Zero;
                    if (h != GameWindow)
                    {
                        GameWindow = h;
                        WindowChanged?.Invoke(this);
                    }
                }
            }
            else
            {
                if (GameWindow != IntPtr.Zero && !Win32.IsWindow(GameWindow))
                {
                    GameWindow = IntPtr.Zero;
                    WindowChanged?.Invoke(this);
                }
                // Grace-период: лаунчер мог закрыться и ещё не запустить игру, или игра перезапускается
                var grace = HasEverHadProcess ? GraceSeconds : Math.Max(GraceSeconds, StartupGraceSeconds);
                if ((now - _lastAliveUtc).TotalSeconds > grace)
                {
                    Finish();
                    return;
                }
            }

            if ((now - _lastHeartbeatUtc).TotalSeconds >= 15)
            {
                _lastHeartbeatUtc = now;
                try { Heartbeat?.Invoke(SessionId, DurationSeconds, CharsRead, LinesRead); } catch (Exception ex) { Log.Error("Heartbeat", ex); }
            }
            Ticked?.Invoke(this);
        }
        catch (Exception ex)
        {
            Log.Error("GameSession.Tick", ex);
        }
        finally
        {
            lock (_sync) _ticking = false;
        }
    }

    private void Finish()
    {
        lock (_sync)
        {
            if (_ended) return;
            _ended = true;
        }
        _timer?.Dispose();
        ReleaseMonitor();
        GameWindow = IntPtr.Zero;
        Ended?.Invoke(this);
    }

    public bool IsEnded => _ended;

    /// <summary>Пользователь вручную указал окно игры (если автоопределение ошиблось).</summary>
    public void SetManualWindow(IntPtr hwnd, uint pid)
    {
        ManualWindow = true;
        GameWindow = hwnd;
        _known[pid] = DateTime.UtcNow;
        WindowChanged?.Invoke(this);
    }

    public void Minimize()
    {
        if (GameWindow != IntPtr.Zero) Win32.ShowWindow(GameWindow, Win32.SW_MINIMIZE);
    }

    public void Restore()
    {
        if (GameWindow == IntPtr.Zero) return;
        if (Win32.IsIconic(GameWindow)) Win32.ShowWindow(GameWindow, Win32.SW_RESTORE);
        Win32.SetForegroundWindow(GameWindow);
    }

    /// <summary>Штатное закрытие: WM_CLOSE окнам игры, ожидание завершения. Процессы не убиваются.</summary>
    public async Task<CloseResult> CloseGracefullyAsync(TimeSpan wait)
    {
        var pids = CurrentPids;
        var wins = WindowFinder.EnumerateTopLevel(pid => pids.Contains(pid));
        if (wins.Count == 0 && GameWindow == IntPtr.Zero) return CloseResult.NoWindow;
        if (GameWindow != IntPtr.Zero) Win32.PostMessage(GameWindow, Win32.WM_CLOSE, IntPtr.Zero, IntPtr.Zero);
        foreach (var w in wins.Where(w => w.Handle != GameWindow))
            Win32.PostMessage(w.Handle, Win32.WM_CLOSE, IntPtr.Zero, IntPtr.Zero);

        var until = DateTime.UtcNow + wait;
        while (DateTime.UtcNow < until)
        {
            await Task.Delay(300);
            if (!pids.Any(IsAlive)) return CloseResult.Exited;
        }
        return CloseResult.StillRunning;
    }

    /// <summary>Принудительное завершение ТОЛЬКО процессов этой игры (вызывать после предупреждения пользователя).</summary>
    public int ForceKill()
    {
        int n = 0;
        foreach (var pid in CurrentPids)
        {
            try
            {
                using var p = Process.GetProcessById((int)pid);
                p.Kill(entireProcessTree: false);
                n++;
            }
            catch (Exception ex) { Log.Warn($"Kill {pid}: {ex.Message}"); }
        }
        return n;
    }

    private static bool IsAlive(uint pid)
    {
        var h = Win32.OpenProcess(Win32.PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        if (h == IntPtr.Zero) return false;
        try { return Win32.GetExitCodeProcess(h, out var code) && code == 259; } // STILL_ACTIVE
        finally { Win32.CloseHandle(h); }
    }

    private int _monitorReleased;
    private void ReleaseMonitor()
    {
        if (Interlocked.Exchange(ref _monitorReleased, 1) == 0) InputActivityMonitor.Instance.Release();
    }

    public void Dispose()
    {
        _timer?.Dispose();
        ReleaseMonitor();
    }
}

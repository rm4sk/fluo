using System.Collections.Concurrent;
using Fluo.Core.Data;
using Fluo.Core.Library;
using Fluo.Core.Models;
using Fluo.Core.Native;
using Fluo.Core.Settings;

namespace Fluo.Core.Launch;

/// <summary>Запуск игр, активные сессии, запись истории в БД и восстановление после аварийного закрытия лаунчера.</summary>
public sealed class SessionManager
{
    private readonly Database _db;
    private readonly SettingsService _settings;
    private readonly ConcurrentDictionary<long, GameSession> _active = new();

    public event Action<GameSession>? SessionStarted;
    public event Action<GameSession>? SessionEnded;
    public event Action<GameSession>? WindowChanged;
    public event Action<GameSession>? Ticked;

    public SessionManager(Database db, SettingsService settings)
    {
        _db = db; _settings = settings;
        _settings.Changed += () => { foreach (var s in _active.Values) ApplySettings(s); };
    }

    private void ApplySettings(GameSession s)
    {
        s.CountOnlyWhenForeground = _settings.Current.CountOnlyWhenForeground;
        s.GraceSeconds = Math.Max(2, _settings.Current.ProcessGraceSeconds);
        s.IdleThresholdSeconds = Math.Max(0, _settings.Current.IdleTimeoutMinutes) * 60;
    }

    public IReadOnlyCollection<GameSession> Active => _active.Values.ToList();
    public GameSession? Get(long gameId) => _active.TryGetValue(gameId, out var s) ? s : null;
    public bool IsRunning(long gameId) => _active.ContainsKey(gameId);

    public GameSession Launch(Game g)
    {
        if (_active.ContainsKey(g.Id)) throw new GameLaunchException("Эта игра уже запущена.");
        var s0 = _settings.Current;
        uint pid = 0;
        bool viaSteam = false;
        if (CanLaunchViaSteam(g))
        {
            try
            {
                SteamLibrary.LaunchGame(g.SteamAppId!.Value, g.LaunchArgs);
                viaSteam = true;
            }
            catch (Exception ex) { Log.Warn($"«{g.Title}»: запуск через Steam не удался ({ex.Message}) — запуск напрямую"); }
        }
        if (!viaSteam)
            pid = GameSession.LaunchProcess(g, new LocaleToolPaths
            {
                LocaleEmulator = s0.LocaleEmulatorPath,
                LocaleRemulator = s0.LocaleRemulatorPath,
                Ntleas = s0.NtleasPath,
                NtleasArgs = new Dictionary<string, string?> { ["ja-JP"] = s0.NtleasArgs, ["ru-RU"] = s0.NtleasArgsRu },
            });
        var sessionId = _db.StartSession(g.Id, g.ResolveExe());
        g.LastPlayedUtc = DateTime.UtcNow;
        if (g.Status == GameStatus.NotStarted && _settings.Current.SetPlayingStatusOnFirstLaunch)
        {
            g.Status = GameStatus.Playing;
            _db.UpdateGame(g);
        }
        var s = new GameSession(g, sessionId, DateTime.UtcNow, 0, pid != 0 ? new[] { pid } : Array.Empty<uint>());
        // Через Steam процесс игры запускает клиент: ждём его появления дольше (Steam мог быть закрыт)
        if (viaSteam) s.StartupGraceSeconds = 120;
        Attach(s);
        Log.Info(viaSteam ? $"Запуск «{g.Title}» через Steam (app {g.SteamAppId}), сессия {sessionId}" : $"Запуск «{g.Title}» (pid {pid}), сессия {sessionId}");
        return s;
    }

    /// <summary>
    /// Запуск через Steam: игра из Steam, включено «Запускать через Steam», клиент установлен.
    /// Эмуляция локали, программа-обёртка и запуск от администратора требуют прямого запуска exe — тогда Steam не используется.
    /// </summary>
    public static bool CanLaunchViaSteam(Game g) =>
        g.SteamAppId != null && g.LaunchViaSteam
        && g.LocaleMethod == LocaleMethod.Off && string.IsNullOrWhiteSpace(g.WrapperPath) && !g.RunAsAdmin
        && SteamLibrary.IsAvailable;

    private void Attach(GameSession s)
    {
        ApplySettings(s);
        s.Heartbeat = (id, sec) => _db.HeartbeatSession(id, sec);
        s.WindowChanged += x => WindowChanged?.Invoke(x);
        s.Ticked += x => Ticked?.Invoke(x);
        s.Ended += OnEnded;
        _active[s.Game.Id] = s;
        s.StartTracking();
        SessionStarted?.Invoke(s);
    }

    private void OnEnded(GameSession s)
    {
        _active.TryRemove(s.Game.Id, out _);
        try
        {
            var dur = s.DurationSeconds;
            if (dur < _settings.Current.MinSessionSeconds)
            {
                _db.DeleteSession(s.SessionId);
                Log.Info($"Сессия {s.SessionId} «{s.Game.Title}» короче {_settings.Current.MinSessionSeconds} с — не сохранена");
            }
            else
            {
                _db.EndSession(s.SessionId, dur);
                Log.Info($"Сессия {s.SessionId} «{s.Game.Title}» завершена: {dur} с");
            }
            var (total, last, lastPlayed) = _db.RecalculatePlaytime(s.Game.Id);
            s.Game.TotalSeconds = total;
            s.Game.LastSessionSeconds = last;
            s.Game.LastPlayedUtc = lastPlayed ?? s.Game.LastPlayedUtc;
        }
        catch (Exception ex) { Log.Error("Завершение сессии", ex); }
        s.Dispose();
        SessionEnded?.Invoke(s);
    }

    /// <summary>
    /// Восстановление незавершённых сессий (лаунчер был закрыт/упал во время игры).
    /// Если игра всё ещё запущена — отслеживание продолжается; время, пока лаунчер был закрыт,
    /// добавляется только если процессы игры были запущены до последнего сохранения (т.е. работали непрерывно).
    /// Иначе сессия закрывается с длительностью на момент последнего сохранения.
    /// </summary>
    public void RecoverUnfinished(IReadOnlyList<Game> games)
    {
        var byId = games.ToDictionary(g => g.Id);
        var scanner = new ProcessScanner();
        foreach (var row in _db.GetUnfinishedSessions())
        {
            try
            {
                if (!byId.TryGetValue(row.GameId, out var g)) { _db.EndSession(row.Id, row.DurationSeconds, SessionState.Recovered); continue; }
                if (_active.ContainsKey(g.Id)) continue;
                var pids = Directory.Exists(g.FolderPath)
                    ? scanner.FindGameProcesses(new HashSet<uint>(), g.FolderPath, Array.Empty<string>())
                    : new HashSet<uint>();
                if (pids.Count > 0)
                {
                    long counted = row.DurationSeconds;
                    var hbFileTime = row.LastHeartbeatUtc.ToFileTimeUtc();
                    bool continuous = pids.All(p => { var c = Win32.GetProcessCreationTime(p); return c != 0 && c <= hbFileTime; });
                    if (continuous && !_settings.Current.CountOnlyWhenForeground && _settings.Current.IdleTimeoutMinutes <= 0)
                        counted += (long)Math.Max(0, (DateTime.UtcNow - row.LastHeartbeatUtc).TotalSeconds);
                    var s = new GameSession(g, row.Id, row.StartUtc, counted, pids);
                    Attach(s);
                    Log.Info($"Сессия {row.Id} «{g.Title}» восстановлена: игра всё ещё запущена");
                }
                else
                {
                    _db.EndSession(row.Id, row.DurationSeconds, SessionState.Recovered);
                    var (total, last, lp) = _db.RecalculatePlaytime(g.Id);
                    g.TotalSeconds = total; g.LastSessionSeconds = last; g.LastPlayedUtc = lp ?? g.LastPlayedUtc;
                    Log.Info($"Сессия {row.Id} «{g.Title}» закрыта после сбоя: {row.DurationSeconds} с");
                }
            }
            catch (Exception ex) { Log.Error("Восстановление сессии", ex); }
        }
    }

    /// <summary>При выходе из лаунчера сохраняем текущую длительность; сессия будет восстановлена при следующем запуске.</summary>
    public void SaveAllOnExit()
    {
        foreach (var s in _active.Values)
        {
            try { _db.HeartbeatSession(s.SessionId, s.DurationSeconds); s.Dispose(); } catch { }
        }
    }
}

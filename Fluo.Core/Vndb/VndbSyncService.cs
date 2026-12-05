using System.Globalization;
using System.Net.NetworkInformation;
using System.Text.RegularExpressions;
using Fluo.Core.Data;
using Fluo.Core.Library;
using Fluo.Core.Models;
using Fluo.Core.Settings;

namespace Fluo.Core.Vndb;

/// <summary>Поля, синхронизируемые с личным списком VNDB.</summary>
public static class SyncFields
{
    public const string Status = "status";
    public const string Vote = "vote";
    public const string Notes = "notes";
    /// <summary>Служебная запись: запись удалена из списка VNDB явным действием пользователя — игра не синхронизируется.</summary>
    public const string Entry = "entry";
    public static readonly string[] All = { Status, Vote, Notes };

    public static string Name(string f) => f switch
    {
        Status => "Статус", Vote => "Оценка", Notes => "Notes", _ => f,
    };
}

/// <summary>Состояние синхронизации поля для отображения в интерфейсе.</summary>
public enum FieldSyncState
{
    Synced,        // Синхронизировано
    Pending,       // Ожидает синхронизации
    Running,       // Синхронизация выполняется
    Error,         // Ошибка синхронизации
    Conflict,      // Требуется разрешить конфликт
    LocalOnly,     // Поле поддерживается только локально / синхронизация поля выключена
    NotConnected,  // Аккаунт не подключён / игра не связана
    Removed,       // Запись удалена из списка VNDB пользователем
    Unknown,       // Ещё не сверялось с VNDB
}

public enum SyncChoice { Skip, UseLocal, UseServer }

/// <summary>Расхождение локальных и серверных данных, требующее решения пользователя.</summary>
public sealed class SyncReviewItem
{
    public Game Game { get; init; } = null!;
    public string Field { get; init; } = "";
    public string LocalValue { get; init; } = "";
    public string ServerValue { get; init; } = "";
    /// <summary>initial — первичная синхронизация; incoming — изменено на VNDB; conflict — изменено и там, и здесь.</summary>
    public string Kind { get; init; } = "";
    public SyncChoice Choice { get; set; }
}

/// <summary>Предложение связать локальную игру без VNDB ID с записью личного списка (единственное совпадение по названию).</summary>
public sealed class SyncLinkSuggestion
{
    public Game Game { get; init; } = null!;
    public string VnId { get; init; } = "";
    public string VnTitle { get; init; } = "";
    public bool Accept { get; set; }
}

public sealed class InitialSyncPlan
{
    public List<SyncReviewItem> Items { get; } = new();
    public List<SyncLinkSuggestion> Links { get; } = new();
    public int MatchedGames { get; set; }
    public int EqualFields { get; set; }
    public int ServerOnlyEntries { get; set; }
    public int UlistTotal { get; set; }
    internal Dictionary<string, UlistEntry> Ulist { get; set; } = new();
}

public sealed class GameSyncField
{
    public string Field { get; init; } = "";
    public FieldSyncState State { get; init; }
    public string LocalValue { get; init; } = "";
    public string? ServerValue { get; init; }
    public string? ConflictValue { get; init; }
    public DateTime? SyncedUtc { get; init; }
    public DateTime? LocalModifiedUtc { get; init; }
    public string? Error { get; init; }
}

/// <summary>
/// Двусторонняя синхронизация личного списка VNDB. Локальная библиотека — основной источник данных:
/// изменения сначала сохраняются в БД, определяется изменённое поле, оно ставится в очередь (vndb_sync_state.pending),
/// затем отправляется PATCH-запросом только с этим полем. Перед отправкой серверное значение сверяется с последним
/// подтверждённым — если запись изменили на сайте, ничего не перезаписывается, а пользователю предлагается выбор.
/// Игровое время в API Kana не поддерживается и не отправляется (кроме необязательной записи в Notes с согласия пользователя).
/// </summary>
public sealed class VndbSyncService
{
    private readonly VndbUserApi _api;
    private readonly Database _db;
    private readonly LibraryService _library;
    private readonly SettingsService _settings;
    private readonly object _lock = new();
    private readonly Dictionary<(long, string), SyncFieldState> _states = new();
    private readonly SemaphoreSlim _run = new(1, 1);
    private readonly HashSet<long> _running = new();
    private Timer? _debounce;
    private string? _token;

    public event Action? Changed;
    /// <summary>Обнаружены изменения на VNDB или конфликты, требующие решения (количество).</summary>
    public event Action<int>? ReviewNeeded;
    /// <summary>Проблема с токеном (недействителен / нет прав).</summary>
    public event Action<string>? AuthProblem;

    public bool IsBusy { get; private set; }
    public bool IsOffline { get; private set; }
    public string StatusText { get; private set; } = "";

    public VndbSyncService(VndbClient client, Database db, LibraryService library, SettingsService settings)
    {
        _api = new VndbUserApi(client);
        _db = db; _library = library; _settings = settings;
    }

    private AppSettings S => _settings.Current;
    public VndbUserApi Api => _api;

    public void Initialize()
    {
        _token = VndbTokenStore.Load();
        try
        {
            foreach (var s in _db.GetSyncStates()) _states[(s.GameId, s.Field)] = s; // очередь восстанавливается после сбоя/перезапуска
        }
        catch (Exception ex) { Log.Error("Загрузка состояния синхронизации VNDB", ex); }
        _db.GameSaved += OnGameSaved;
        NetworkChange.NetworkAvailabilityChanged += (_, e) =>
        {
            if (e.IsAvailable && IsConnected && S.VndbSyncEnabled) Schedule(TimeSpan.FromSeconds(5));
        };
        UpdateStatusText();
    }

    // ============================ Аккаунт ============================
    public bool IsConnected => S.VndbUserId != null && _token != null;
    public bool CanWrite => S.VndbPermissions.Contains("listwrite");

    public async Task<VndbAuthInfo> ConnectAsync(string token, CancellationToken ct)
    {
        token = token.Trim();
        if (token.Length < 10) throw new VndbException("Токен слишком короткий — скопируйте его полностью.", false);
        var info = await _api.GetAuthInfoAsync(token, ct);
        if (!info.CanRead || !info.CanWrite)
            throw new VndbException("У токена нет нужных разрешений. При создании токена на VNDB отметьте «listread» (чтение списка) и «listwrite» (изменение списка).", false, null, 403);
        var sameUser = S.VndbUserId == info.Id;
        VndbTokenStore.Save(token);
        _token = token;
        if (!sameUser)
        {
            // Другой аккаунт — прежние подтверждённые серверные значения к нему не относятся
            _db.DeleteSyncStates();
            lock (_lock) _states.Clear();
        }
        _settings.Update(s =>
        {
            s.VndbUserId = info.Id;
            s.VndbUsername = info.Username;
            s.VndbPermissions = info.Permissions;
            s.VndbConnectedUtc = DateTime.UtcNow;
            s.VndbTokenCheckedUtc = DateTime.UtcNow;
            s.VndbTokenInvalid = false;
            if (!sameUser) { s.VndbInitialSyncDone = false; s.VndbLastSyncUtc = null; s.VndbLastCheckUtc = null; }
        });
        AddLog(null, null, "connect", null, "ok", $"Подключён аккаунт {info.Username} ({info.Id})");
        RaiseChanged();
        return info;
    }

    /// <summary>Отключение аккаунта: удаляется только токен. Локальная библиотека, оценки, Notes и статистика не затрагиваются.</summary>
    public void Disconnect()
    {
        VndbTokenStore.Delete();
        _token = null;
        var name = S.VndbUsername;
        _settings.Update(s => { s.VndbTokenInvalid = false; s.VndbPermissions = new(); });
        AddLog(null, null, "disconnect", null, "ok", $"Аккаунт {name} отключён. Локальные данные сохранены.");
        RaiseChanged();
    }

    /// <summary>Полностью забыть аккаунт (имя, ID и состояние синхронизации). Локальные данные игр не изменяются.</summary>
    public void Forget()
    {
        Disconnect();
        _db.DeleteSyncStates();
        lock (_lock) _states.Clear();
        _settings.Update(s =>
        {
            s.VndbUserId = null; s.VndbUsername = null; s.VndbConnectedUtc = null; s.VndbInitialSyncDone = false;
            s.VndbLastSyncUtc = null; s.VndbLastCheckUtc = null;
        });
        RaiseChanged();
    }

    public bool HasStoredToken => _token != null;

    /// <summary>Проверка действительности токена и разрешений (не чаще раза в 6 часов, или принудительно).</summary>
    public async Task<bool> EnsureTokenAsync(bool force, CancellationToken ct)
    {
        if (_token == null) return false;
        if (!force && !S.VndbTokenInvalid && S.VndbTokenCheckedUtc is DateTime t && DateTime.UtcNow - t < TimeSpan.FromHours(6)) return true;
        try
        {
            var info = await _api.GetAuthInfoAsync(_token, ct);
            var ok = info.CanRead && info.CanWrite && info.Id == S.VndbUserId;
            _settings.Update(s =>
            {
                s.VndbTokenCheckedUtc = DateTime.UtcNow;
                s.VndbPermissions = info.Permissions;
                s.VndbUsername = info.Username;
                s.VndbTokenInvalid = !ok;
            });
            if (!ok)
            {
                var msg = info.Id != S.VndbUserId ? "Токен принадлежит другому аккаунту. Подключите аккаунт заново." : "У токена нет разрешений listread/listwrite. Создайте новый токен.";
                AddLog(null, null, "authinfo", null, "error", msg);
                AuthProblem?.Invoke(msg);
            }
            return ok;
        }
        catch (VndbException ex) when (ex.IsAuthError)
        {
            _settings.Update(s => { s.VndbTokenInvalid = true; s.VndbTokenCheckedUtc = DateTime.UtcNow; });
            AddLog(null, null, "authinfo", null, "error", "Токен недействителен или истёк срок действия");
            AuthProblem?.Invoke("Токен VNDB недействителен или отозван. Подключите аккаунт заново в настройках.");
            RaiseChanged();
            return false;
        }
    }

    // ============================ Кодирование значений ============================
    public static string? StatusLabel(GameStatus s) => s switch
    {
        GameStatus.Playing => "1",
        GameStatus.Completed => "2",
        GameStatus.Paused or GameStatus.Postponed => "3",
        GameStatus.Dropped => "4",
        _ => null,
    };

    public static string VndbStatusName(string? enc) => string.IsNullOrEmpty(enc) ? "без статуса" : string.Join(" + ", enc.Split(',').Select(x => x switch
    {
        "1" => "Playing", "2" => "Finished", "3" => "Stalled", "4" => "Dropped", _ => x,
    }));

    public static GameStatus StatusFromServer(string enc, GameStatus current)
    {
        var labels = enc.Split(',', StringSplitOptions.RemoveEmptyEntries);
        if (labels.Length == 0) return GameStatus.NotStarted;
        // Если локальный статус уже соответствует одной из меток — оставляем (Приостановлена/Отложена → Stalled)
        if (StatusLabel(current) is { } cl && labels.Contains(cl)) return current;
        return labels[0] switch
        {
            "1" => GameStatus.Playing, "2" => GameStatus.Completed, "3" => GameStatus.Paused, "4" => GameStatus.Dropped, _ => current,
        };
    }

    private const string PlaytimePrefix = "[Fluo] Игровое время в лаунчере: ";
    private static readonly Regex PlaytimeBlock = new(@"(\n\n)?" + Regex.Escape(PlaytimePrefix) + @"[^\n]*\z", RegexOptions.Compiled);

    public static string PlaytimeText(long seconds)
    {
        var h = seconds / 3600; var m = seconds % 3600 / 60;
        return h > 0 ? $"{h} ч {m} мин" : $"{m} мин";
    }

    /// <summary>Добавляет к тексту Notes строку с игровым временем (в конце, отдельным абзацем).</summary>
    public static string ComposeNotes(string user, long seconds)
        => user + (user.Length > 0 ? "\n\n" : "") + PlaytimePrefix + PlaytimeText(seconds);

    /// <summary>Удаляет только автоматически добавленную приложением строку с игровым временем.</summary>
    public static string StripPlaytime(string? notes) => notes == null ? "" : PlaytimeBlock.Replace(notes.Replace("\r\n", "\n"), "");

    private string EncodeLocal(Game g, string field) => field switch
    {
        SyncFields.Status => StatusLabel(g.Status) ?? "",
        SyncFields.Vote => g.UserRating is double r ? ((int)Math.Round(r * 10)).ToString(CultureInfo.InvariantCulture) : "",
        SyncFields.Notes => S.VndbPlaytimeInNotes && S.VndbPlaytimeConsent && g.TotalSeconds > 0
            ? ComposeNotes(Norm(g.VndbNotes), g.TotalSeconds) : Norm(g.VndbNotes),
        _ => "",
    };

    private static string Norm(string? s) => (s ?? "").Replace("\r\n", "\n");

    public static string EncodeServer(UlistEntry? e, string field)
    {
        if (e == null) return "";
        return field switch
        {
            SyncFields.Status => string.Join(",", e.Labels.Where(l => VndbUserApi.StatusLabels.Contains(l)).OrderBy(x => x)),
            SyncFields.Vote => e.Vote is int v ? v.ToString(CultureInfo.InvariantCulture) : "",
            SyncFields.Notes => Norm(e.Notes),
            _ => "",
        };
    }

    /// <summary>Человекочитаемое значение поля.</summary>
    public static string Display(string field, string? enc)
    {
        if (enc == null) return "—";
        switch (field)
        {
            case SyncFields.Status: return VndbStatusName(enc);
            case SyncFields.Vote:
                return int.TryParse(enc, out var v) ? (v / 10.0).ToString("0.0", CultureInfo.InvariantCulture) : "нет оценки";
            default:
                if (enc.Length == 0) return "(пусто)";
                var one = enc.Replace('\n', ' ');
                return one.Length > 90 ? one[..90] + "…" : one;
        }
    }

    private bool FieldEnabled(string f) => f switch
    {
        SyncFields.Status => S.VndbSyncStatus,
        SyncFields.Vote => S.VndbSyncVote,
        SyncFields.Notes => S.VndbSyncNotes,
        _ => false,
    };

    // ============================ Локальные изменения ============================
    private SyncFieldState? Get(long gameId, string field)
    {
        lock (_lock) return _states.TryGetValue((gameId, field), out var s) ? s : null;
    }

    private void Put(SyncFieldState s)
    {
        lock (_lock) _states[(s.GameId, s.Field)] = s;
        try { _db.SaveSyncState(s); } catch (Exception ex) { Log.Warn("Сохранение состояния синхронизации: " + ex.Message); }
    }

    public bool IsRemoved(long gameId) => Get(gameId, SyncFields.Entry)?.LocalValue == "removed";

    private void OnGameSaved(Game g)
    {
        if (S.VndbUserId == null || g.VndbId == null || !S.VndbInitialSyncDone) return;
        if (TrackLocal(g))
        {
            RaiseChanged();
            if (S.VndbSyncEnabled && IsConnected) Schedule(TimeSpan.FromSeconds(3));
        }
    }

    /// <summary>Определяет, какие поля изменились локально, и ставит их в очередь. Возвращает true, если что-то изменилось.</summary>
    private bool TrackLocal(Game g)
    {
        if (g.VndbId == null) return false;
        bool changed = false;
        if (SyncFields.All.Append(SyncFields.Entry).Select(f => Get(g.Id, f)).Any(s => s != null && !string.Equals(s.VndbId, g.VndbId, StringComparison.OrdinalIgnoreCase)))
        {
            // Игра перепривязана к другой VN — прежние данные синхронизации недействительны
            lock (_lock) foreach (var f in SyncFields.All.Append(SyncFields.Entry)) _states.Remove((g.Id, f));
            try { _db.DeleteSyncStates(g.Id); } catch (Exception ex) { Log.Warn(ex.Message); }
            changed = true;
        }
        foreach (var f in SyncFields.All)
        {
            var enc = EncodeLocal(g, f);
            var st = Get(g.Id, f);
            if (st == null)
            {
                Put(new SyncFieldState
                {
                    GameId = g.Id, Field = f, VndbId = g.VndbId, LocalValue = enc, ServerKnown = false,
                    LocalModifiedUtc = DateTime.UtcNow, Pending = enc.Length > 0,
                });
                changed = true;
                continue;
            }
            if (st.LocalValue == enc) continue;
            var n = st.Clone();
            n.LocalValue = enc;
            n.LocalModifiedUtc = DateTime.UtcNow;
            n.Pending = !(n.ServerKnown && n.ServerValue == enc && n.ConflictKind == null);
            n.Attempts = 0;
            n.LastError = null;
            if (n.ConflictKind == "incoming") n.ConflictKind = "conflict"; // изменено и на сайте, и в лаунчере
            Put(n);
            changed = true;
        }
        return changed;
    }

    public void Schedule(TimeSpan delay)
    {
        _debounce?.Dispose();
        _debounce = new Timer(_ => _ = ProcessAsync(false, CancellationToken.None), null, delay, Timeout.InfiniteTimeSpan);
    }

    // ============================ Синхронизация ============================
    /// <summary>
    /// Отправка очереди. full=true — дополнительно проверить все связанные игры на изменения на сайте VNDB.
    /// manual=true — повторить и операции, завершившиеся ошибкой.
    /// </summary>
    public async Task ProcessAsync(bool full, CancellationToken ct, bool manual = false)
    {
        if (!IsConnected || !S.VndbInitialSyncDone) return;
        if (!await _run.WaitAsync(0, ct))
        {
            if (manual || full) await _run.WaitAsync(ct); else return;
        }
        IsBusy = true;
        SetStatus("Синхронизация с VNDB…");
        int sent = 0, failed = 0, newReview = 0;
        try
        {
            if (!await EnsureTokenAsync(false, ct)) { SetStatus("Токен VNDB недействителен — подключите аккаунт заново"); return; }

            var games = _library.Games.Where(g => g.VndbId != null).ToList();
            foreach (var g in games) TrackLocal(g); // учесть изменения, сделанные в обход сохранения (например, игровое время)

            var targets = games.Where(g => !IsRemoved(g.Id) && (full || SyncFields.All.Any(f =>
            {
                var st = Get(g.Id, f);
                return st != null && (st.Pending || !st.ServerKnown) && st.ConflictKind == null && (manual || st.Attempts < 3);
            }))).ToList();
            if (targets.Count == 0) { IsOffline = false; return; }

            lock (_lock) foreach (var g in targets) _running.Add(g.Id);
            RaiseChanged();

            var server = await _api.GetUlistAsync(_token!, S.VndbUserId!, targets.Select(g => g.VndbId!).ToList(), false, ct);
            IsOffline = false;

            foreach (var g in targets)
            {
                ct.ThrowIfCancellationRequested();
                server.TryGetValue(g.VndbId!, out var entry);
                var (patch, fields, review) = Reconcile(g, entry, manual);
                newReview += review;
                if (patch.IsEmpty || !CanWrite) continue;
                try
                {
                    await _api.PatchAsync(_token!, g.VndbId!, patch, ct);
                    foreach (var f in fields)
                    {
                        var st = Get(g.Id, f)!.Clone();
                        st.ServerValue = st.LocalValue;
                        st.ServerKnown = true;
                        st.Pending = false;
                        st.SyncedUtc = DateTime.UtcNow;
                        st.LastError = null;
                        st.Attempts = 0;
                        Put(st);
                    }
                    sent++;
                    AddLog(g.Id, g.VndbId, entry == null ? "add+patch" : "patch", patch.Describe(), "ok",
                        $"{g.DisplayTitle}: {string.Join("; ", fields.Select(f => SyncFields.Name(f) + " → " + Display(f, Get(g.Id, f)?.LocalValue)))}");
                }
                catch (VndbException ex) when (ex.IsNetworkError && !ex.IsAuthError && ex.StatusCode == 0)
                {
                    IsOffline = true;
                    MarkError(g, fields, ex.Message, countAttempt: false);
                    AddLog(g.Id, g.VndbId, "patch", patch.Describe(), "offline", ex.Message);
                    break; // нет сети — остальные изменения остаются в очереди
                }
                catch (VndbException ex) when (ex.IsAuthError)
                {
                    MarkError(g, fields, ex.Message, countAttempt: false);
                    AddLog(g.Id, g.VndbId, "patch", patch.Describe(), "error", ex.Message);
                    await EnsureTokenAsync(true, ct);
                    break;
                }
                catch (VndbException ex) when (ex.IsRateLimit)
                {
                    MarkError(g, fields, ex.Message, countAttempt: false);
                    AddLog(g.Id, g.VndbId, "patch", patch.Describe(), "ratelimit", ex.Message);
                    Schedule(TimeSpan.FromMinutes(2));
                    break;
                }
                catch (VndbException ex)
                {
                    failed++;
                    MarkError(g, fields, ex.Message, countAttempt: true);
                    AddLog(g.Id, g.VndbId, "patch", patch.Describe(), "error", ex.Message);
                }
            }

            _settings.Current.VndbLastSyncUtc = DateTime.UtcNow;
            if (full) _settings.Current.VndbLastCheckUtc = DateTime.UtcNow;
            _settings.Save();
            if (full) AddLog(null, null, "check", null, "ok", $"Проверено записей: {targets.Count}; отправлено: {sent}; ошибок: {failed}; требуют решения: {newReview}");
        }
        catch (OperationCanceledException) { }
        catch (VndbException ex) when (ex.StatusCode == 0 || ex.IsNetworkError)
        {
            IsOffline = true;
            AddLog(null, null, full ? "check" : "sync", null, "offline", ex.Message);
        }
        catch (VndbException ex) when (ex.IsAuthError)
        {
            AddLog(null, null, "sync", null, "error", ex.Message);
            await EnsureTokenAsync(true, CancellationToken.None);
        }
        catch (Exception ex)
        {
            Log.Error("Синхронизация VNDB", ex);
            AddLog(null, null, "sync", null, "error", ex.Message);
        }
        finally
        {
            lock (_lock) _running.Clear();
            IsBusy = false;
            _run.Release();
            UpdateStatusText();
            RaiseChanged();
            if (newReview > 0) ReviewNeeded?.Invoke(ReviewCount);
        }
    }

    private void MarkError(Game g, IEnumerable<string> fields, string msg, bool countAttempt)
    {
        foreach (var f in fields)
        {
            var st = Get(g.Id, f)?.Clone();
            if (st == null) continue;
            st.LastError = msg;
            if (countAttempt) st.Attempts++;
            Put(st);
        }
    }

    /// <summary>Сверка локальных и серверных значений одной записи. Возвращает PATCH только для изменённых локально полей.</summary>
    private (UlistPatch patch, List<string> fields, int review) Reconcile(Game g, UlistEntry? entry, bool manual)
    {
        var patch = new UlistPatch();
        var fields = new List<string>();
        int review = 0;
        foreach (var f in SyncFields.All)
        {
            var st = Get(g.Id, f);
            if (st == null) continue;
            var server = EncodeServer(entry, f);
            var local = st.LocalValue ?? "";
            var n = st.Clone();
            if (local == server)
            {
                // Значения совпадают — поле синхронизировано
                if (!n.ServerKnown || n.ServerValue != server || n.Pending || n.ConflictKind != null) n.SyncedUtc = DateTime.UtcNow;
                n.ServerValue = server; n.ServerKnown = true; n.Pending = false; n.ConflictKind = null; n.ConflictValue = null; n.LastError = null;
                Put(n);
                continue;
            }
            if (n.ConflictKind != null)
            {
                // Ждёт решения пользователя: ничего не перезаписываем, только обновляем серверное значение
                if (n.ConflictValue != server) { n.ConflictValue = server; Put(n); }
                continue;
            }
            if (!n.ServerKnown)
            {
                if (server.Length == 0)
                {
                    n.ServerKnown = true; n.ServerValue = ""; n.Pending = true;
                    Put(n);
                }
                else
                {
                    n.ConflictKind = local.Length == 0 ? "incoming" : "conflict";
                    n.ConflictValue = server;
                    Put(n);
                    review++;
                    continue;
                }
            }
            else if (server != n.ServerValue)
            {
                // Поле изменено на сайте VNDB после последней синхронизации
                n.ConflictKind = n.Pending ? "conflict" : "incoming";
                n.ConflictValue = server;
                Put(n);
                review++;
                continue;
            }
            else if (!n.Pending)
            {
                n.Pending = true;
                Put(n);
            }

            if (!FieldEnabled(f) || (!manual && n.Attempts >= 3)) continue;
            AddToPatch(patch, f, local, server);
            fields.Add(f);
        }
        return (patch, fields, review);
    }

    private static void AddToPatch(UlistPatch patch, string field, string local, string server)
    {
        switch (field)
        {
            case SyncFields.Status:
                // При смене статуса снимаем прежние метки статуса и ставим новую. «Не начата» — только снятие меток, запись не удаляется.
                var cur = server.Split(',', StringSplitOptions.RemoveEmptyEntries).Select(int.Parse).ToHashSet();
                if (local.Length > 0)
                {
                    var l = int.Parse(local);
                    patch.LabelsSet.Add(l);
                    patch.LabelsUnset.AddRange(VndbUserApi.StatusLabels.Where(x => x != l && cur.Contains(x)));
                    if (cur.Count == 0) patch.LabelsUnset.AddRange(VndbUserApi.StatusLabels.Where(x => x != l));
                }
                else patch.LabelsUnset.AddRange(VndbUserApi.StatusLabels);
                patch.LabelsUnset.Sort();
                break;
            case SyncFields.Vote:
                patch.SetVote = true;
                patch.Vote = int.TryParse(local, out var v) ? Math.Clamp(v, 10, 100) : null;
                break;
            case SyncFields.Notes:
                patch.SetNotes = true;
                patch.Notes = local;
                break;
        }
    }

    // ============================ Конфликты и входящие изменения ============================
    public int PendingCount { get { lock (_lock) return _states.Values.Count(s => s.Pending && s.ConflictKind == null && s.Field != SyncFields.Entry); } }
    public int ReviewCount { get { lock (_lock) return _states.Values.Count(s => s.ConflictKind != null); } }
    public int ErrorCount { get { lock (_lock) return _states.Values.Count(s => s.Pending && s.LastError != null); } }

    public List<SyncReviewItem> GetReviewItems()
    {
        List<SyncFieldState> list;
        lock (_lock) list = _states.Values.Where(s => s.ConflictKind != null).ToList();
        var res = new List<SyncReviewItem>();
        foreach (var s in list)
        {
            var g = _library.Find(s.GameId);
            if (g == null) continue;
            res.Add(new SyncReviewItem
            {
                Game = g, Field = s.Field, LocalValue = s.LocalValue ?? "", ServerValue = s.ConflictValue ?? "", Kind = s.ConflictKind!,
                Choice = s.ConflictKind == "incoming" ? SyncChoice.UseServer : SyncChoice.Skip,
            });
        }
        return res.OrderBy(r => r.Game.DisplayTitle).ThenBy(r => Array.IndexOf(SyncFields.All, r.Field)).ToList();
    }

    /// <summary>Очередь: поля, ожидающие отправки (для отображения в настройках).</summary>
    public List<(Game game, SyncFieldState state)> GetQueue()
    {
        List<SyncFieldState> list;
        lock (_lock) list = _states.Values.Where(s => (s.Pending || s.ConflictKind != null) && s.Field != SyncFields.Entry).Select(s => s.Clone()).ToList();
        return list.Select(s => (_library.Find(s.GameId), s)).Where(x => x.Item1 != null)
            .Select(x => (x.Item1!, x.s)).OrderBy(x => x.Item1.DisplayTitle).ToList();
    }

    /// <summary>Применение решений пользователя. Каждое поле разрешается независимо.</summary>
    public void ApplyChoices(IEnumerable<SyncReviewItem> items)
    {
        foreach (var it in items)
        {
            if (it.Choice == SyncChoice.Skip) continue;
            var st = Get(it.Game.Id, it.Field);
            if (st == null) continue;
            var n = st.Clone();
            n.ServerValue = it.ServerValue;
            n.ServerKnown = true;
            n.ConflictKind = null;
            n.ConflictValue = null;
            n.LastError = null;
            n.Attempts = 0;
            if (it.Choice == SyncChoice.UseServer)
            {
                n.Pending = false;
                n.SyncedUtc = DateTime.UtcNow;
                Put(n);
                ApplyServerValue(it.Game, it.Field, it.ServerValue);
                AddLog(it.Game.Id, it.Game.VndbId, "import", SyncFields.Name(it.Field), "ok", $"{it.Game.DisplayTitle}: принято значение VNDB «{Display(it.Field, it.ServerValue)}»");
            }
            else
            {
                n.Pending = (n.LocalValue ?? "") != it.ServerValue;
                Put(n);
                AddLog(it.Game.Id, it.Game.VndbId, "resolve", SyncFields.Name(it.Field), "ok", $"{it.Game.DisplayTitle}: оставлено значение лаунчера «{Display(it.Field, n.LocalValue)}»");
            }
        }
        RaiseChanged();
        if (S.VndbSyncEnabled) Schedule(TimeSpan.FromSeconds(1));
    }

    private void ApplyServerValue(Game g, string field, string server)
    {
        switch (field)
        {
            case SyncFields.Status: g.Status = StatusFromServer(server, g.Status); break;
            case SyncFields.Vote: g.UserRating = int.TryParse(server, out var v) ? Game.NormalizeRating(v / 10.0) : null; break;
            case SyncFields.Notes:
                var t = StripPlaytime(server);
                g.VndbNotes = t.Length == 0 ? null : t;
                break;
        }
        _library.Save(g); // TrackLocal: локальное значение совпадёт с подтверждённым серверным — повторной отправки не будет
    }

    // ============================ Первичная синхронизация ============================
    public async Task<InitialSyncPlan> BuildInitialPlanAsync(CancellationToken ct)
    {
        if (!IsConnected) throw new InvalidOperationException("Аккаунт VNDB не подключён.");
        var plan = new InitialSyncPlan();
        var ulist = await _api.GetUlistAsync(_token!, S.VndbUserId!, null, true, ct);
        plan.Ulist = ulist;
        plan.UlistTotal = ulist.Count;
        var games = _library.Games;
        var linkedIds = games.Where(g => g.VndbId != null).Select(g => g.VndbId!).ToHashSet(StringComparer.OrdinalIgnoreCase);
        plan.ServerOnlyEntries = ulist.Keys.Count(k => !linkedIds.Contains(k));

        foreach (var g in games.Where(g => g.VndbId != null))
        {
            ulist.TryGetValue(g.VndbId!, out var e);
            bool any = false;
            foreach (var f in SyncFields.All)
            {
                var local = EncodeLocal(g, f);
                var server = EncodeServer(e, f);
                if (local == server) { if (e != null) plan.EqualFields++; continue; }
                any = true;
                plan.Items.Add(new SyncReviewItem
                {
                    Game = g, Field = f, LocalValue = local, ServerValue = server, Kind = "initial",
                    Choice = local.Length == 0 ? SyncChoice.UseServer : SyncChoice.UseLocal,
                });
            }
            if (e != null || any) plan.MatchedGames++;
        }

        // Игры без VNDB ID: предлагаем связь, только если название однозначно совпадает с одной записью списка
        var free = ulist.Values.Where(e => !linkedIds.Contains(e.VnId)).ToList();
        foreach (var g in games.Where(g => g.VndbId == null))
        {
            var key = TitleKey(g.DisplayTitle);
            if (key.Length < 3) continue;
            var matches = free.Where(e => TitleKey(e.Title) == key || TitleKey(e.AltTitle) == key).ToList();
            if (matches.Count != 1) continue; // несколько возможных совпадений — не сопоставляем по названию
            if (games.Count(x => x.VndbId == null && TitleKey(x.DisplayTitle) == key) != 1) continue;
            plan.Links.Add(new SyncLinkSuggestion { Game = g, VnId = matches[0].VnId, VnTitle = matches[0].Title ?? matches[0].VnId });
        }
        return plan;
    }

    private static string TitleKey(string? s)
    {
        if (string.IsNullOrWhiteSpace(s)) return "";
        var sb = new System.Text.StringBuilder();
        foreach (var ch in s.ToLowerInvariant()) if (char.IsLetterOrDigit(ch)) sb.Append(ch);
        return sb.ToString();
    }

    /// <summary>
    /// Применение первичной синхронизации после подтверждения пользователем. Перед изменениями создаётся резервная копия базы.
    /// Связывание новых игр выполняет вызывающий код (с загрузкой метаданных); затем эти игры сверяются при следующей проверке.
    /// </summary>
    public void ApplyInitialPlan(InitialSyncPlan plan)
    {
        BackupDatabase("vndb-initial");
        var games = _library.Games.Where(g => g.VndbId != null).ToList();
        var decided = plan.Items.ToLookup(i => (i.Game.Id, i.Field));
        foreach (var g in games)
        {
            plan.Ulist.TryGetValue(g.VndbId!, out var e);
            foreach (var f in SyncFields.All)
            {
                var local = EncodeLocal(g, f);
                var server = EncodeServer(e, f);
                var st = new SyncFieldState
                {
                    GameId = g.Id, Field = f, VndbId = g.VndbId!, LocalValue = local, ServerValue = server, ServerKnown = true,
                    LocalModifiedUtc = DateTime.UtcNow,
                };
                var item = decided[(g.Id, f)].FirstOrDefault();
                if (local == server) { st.SyncedUtc = DateTime.UtcNow; Put(st); continue; }
                if (item == null) continue; // игра связана после построения плана — будет сверена при следующей проверке
                switch (item.Choice)
                {
                    case SyncChoice.UseLocal: st.Pending = true; Put(st); break;
                    case SyncChoice.UseServer:
                        st.SyncedUtc = DateTime.UtcNow; Put(st);
                        break;
                    default:
                        st.ConflictKind = "conflict"; st.ConflictValue = server; Put(st);
                        break;
                }
            }
        }
        _settings.Update(s => s.VndbInitialSyncDone = true);
        // Импорт значений VNDB в локальную базу (после того как флаг первичной синхронизации установлен — TrackLocal увидит совпадение)
        foreach (var it in plan.Items.Where(i => i.Choice == SyncChoice.UseServer))
        {
            ApplyServerValue(it.Game, it.Field, it.ServerValue);
        }
        AddLog(null, null, "initial", null, "ok",
            $"Первичная синхронизация: сопоставлено игр {plan.MatchedGames}; в VNDB → {plan.Items.Count(i => i.Choice == SyncChoice.UseLocal)}, " +
            $"из VNDB ← {plan.Items.Count(i => i.Choice == SyncChoice.UseServer)}, отложено {plan.Items.Count(i => i.Choice == SyncChoice.Skip)}");
        RaiseChanged();
    }

    public void BackupDatabase(string reason)
    {
        try
        {
            Directory.CreateDirectory(AppPaths.BackupsDir);
            var file = Path.Combine(AppPaths.BackupsDir, $"library-before-{reason}-{DateTime.Now:yyyyMMdd-HHmmss}.db");
            _db.BackupTo(file);
            AddLog(null, null, "backup", null, "ok", "Резервная копия базы: " + Path.GetFileName(file));
        }
        catch (Exception ex)
        {
            Log.Error("Резервная копия перед синхронизацией", ex);
            throw new InvalidOperationException("Не удалось создать резервную копию базы перед изменением данных: " + ex.Message, ex);
        }
    }

    // ============================ Явные операции с записью ============================
    /// <summary>Удалить тайтл из личного списка VNDB (только по явному действию пользователя). Локальные данные не меняются.</summary>
    public async Task DeleteEntryAsync(Game g, CancellationToken ct)
    {
        if (!IsConnected || g.VndbId == null) return;
        if (!await EnsureTokenAsync(false, ct)) throw new VndbException("Токен VNDB недействителен.", false, null, 401);
        await _api.DeleteAsync(_token!, g.VndbId, ct);
        foreach (var f in SyncFields.All)
        {
            var st = Get(g.Id, f)?.Clone() ?? new SyncFieldState { GameId = g.Id, Field = f, VndbId = g.VndbId, LocalValue = EncodeLocal(g, f) };
            st.ServerValue = ""; st.ServerKnown = true; st.Pending = false; st.ConflictKind = null; st.ConflictValue = null; st.LastError = null;
            Put(st);
        }
        Put(new SyncFieldState { GameId = g.Id, Field = SyncFields.Entry, VndbId = g.VndbId, LocalValue = "removed", ServerKnown = true });
        AddLog(g.Id, g.VndbId, "delete", null, "ok", $"{g.DisplayTitle}: запись удалена из списка VNDB по запросу пользователя");
        RaiseChanged();
    }

    /// <summary>Вернуть синхронизацию игры (после удаления записи) или сбросить сведения о сервере для повторной сверки.</summary>
    public void ResetGame(Game g)
    {
        lock (_lock)
        {
            foreach (var f in SyncFields.All.Append(SyncFields.Entry)) _states.Remove((g.Id, f));
        }
        _db.DeleteSyncStates(g.Id);
        TrackLocal(g);
        RaiseChanged();
        if (S.VndbSyncEnabled) Schedule(TimeSpan.FromSeconds(1));
    }

    /// <summary>Сброс счётчика ошибок — неудачные операции будут отправлены снова.</summary>
    public void RetryFailed()
    {
        List<SyncFieldState> list;
        lock (_lock) list = _states.Values.Where(s => s.Pending && (s.Attempts > 0 || s.LastError != null)).Select(s => s.Clone()).ToList();
        foreach (var s in list) { s.Attempts = 0; s.LastError = null; Put(s); }
        RaiseChanged();
    }

    // ============================ Информация для интерфейса ============================
    public List<GameSyncField> GetGameInfo(Game g)
    {
        var res = new List<GameSyncField>();
        bool removed = IsRemoved(g.Id);
        bool running;
        lock (_lock) running = _running.Contains(g.Id);
        foreach (var f in SyncFields.All)
        {
            var st = Get(g.Id, f);
            FieldSyncState state;
            if (!IsConnected || g.VndbId == null) state = FieldSyncState.NotConnected;
            else if (removed) state = FieldSyncState.Removed;
            else if (st == null || st.VndbId != g.VndbId) state = FieldSyncState.Unknown;
            else if (st.ConflictKind != null) state = FieldSyncState.Conflict;
            else if (!FieldEnabled(f)) state = st.Pending ? FieldSyncState.LocalOnly : (st.ServerKnown ? FieldSyncState.Synced : FieldSyncState.LocalOnly);
            else if (running && st.Pending) state = FieldSyncState.Running;
            else if (st.Pending && st.LastError != null) state = FieldSyncState.Error;
            else if (st.Pending) state = FieldSyncState.Pending;
            else if (!st.ServerKnown) state = FieldSyncState.Unknown;
            else state = FieldSyncState.Synced;
            res.Add(new GameSyncField
            {
                Field = f, State = state, LocalValue = EncodeLocal(g, f), ServerValue = st?.ServerKnown == true ? st.ServerValue : null,
                ConflictValue = st?.ConflictValue, SyncedUtc = st?.SyncedUtc, LocalModifiedUtc = st?.LocalModifiedUtc, Error = st?.LastError,
            });
        }
        return res;
    }

    public static string StateName(FieldSyncState s) => s switch
    {
        FieldSyncState.Synced => "Синхронизировано",
        FieldSyncState.Pending => "Ожидает синхронизации",
        FieldSyncState.Running => "Синхронизация выполняется",
        FieldSyncState.Error => "Ошибка синхронизации",
        FieldSyncState.Conflict => "Требуется разрешить конфликт",
        FieldSyncState.LocalOnly => "Поле поддерживается только локально",
        FieldSyncState.NotConnected => "Аккаунт VNDB не подключён",
        FieldSyncState.Removed => "Запись удалена из списка VNDB",
        _ => "Ещё не сверено с VNDB",
    };

    public List<SyncLogEntry> GetLog(int limit = 300) => _db.GetSyncLog(limit);

    private void AddLog(long? gameId, string? vndbId, string op, string? fields, string result, string? message)
    {
        // Токен в журнал не попадает: в сообщения пишутся только названия, поля и тексты ошибок API
        _db.AddSyncLog(new SyncLogEntry { TimeUtc = DateTime.UtcNow, GameId = gameId, VndbId = vndbId, Operation = op, Fields = fields, Result = result, Message = message });
        if (result is "error") Log.Warn($"VNDB sync {op}: {message}");
    }

    private void SetStatus(string s) { StatusText = s; RaiseChanged(); }

    private void UpdateStatusText()
    {
        if (S.VndbUserId == null) { StatusText = ""; return; }
        if (_token == null) { StatusText = "Аккаунт VNDB отключён"; return; }
        if (S.VndbTokenInvalid) { StatusText = "Токен VNDB недействителен"; return; }
        var parts = new List<string>();
        int p = PendingCount, r = ReviewCount, e = ErrorCount;
        if (IsOffline) parts.Add("VNDB: нет соединения");
        if (p > 0) parts.Add($"ожидают синхронизации: {p}");
        if (e > 0) parts.Add($"ошибок: {e}");
        if (r > 0) parts.Add($"требуют решения: {r}");
        StatusText = parts.Count > 0 ? "VNDB · " + string.Join(" · ", parts) : "";
    }

    private void RaiseChanged()
    {
        if (!IsBusy) UpdateStatusText();
        Changed?.Invoke();
    }
}

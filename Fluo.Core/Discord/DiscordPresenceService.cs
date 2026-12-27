using System.Globalization;
using Fluo.Core.Launch;
using Fluo.Core.Models;
using Fluo.Core.Settings;

namespace Fluo.Core.Discord;

/// <summary>
/// Интеграция с Discord Rich Presence: показывает в профиле Discord текущую визуальную новеллу,
/// время чтения, прочитанные символы, обложку и ссылку на VNDB (с защитой от спойлеров/NSFW).
/// </summary>
public sealed class DiscordPresenceService : IDisposable
{
    /// <summary>
    /// Встроенный Discord Application ID для Fluo (можно задать при сборке или указать свой в Настройках → Интеграция с Discord).
    /// </summary>
    public const string DefaultClientId = "";

    private const string FluoIconUrl = "https://raw.githubusercontent.com/rm4sk/fluo/main/Fluo.App/Assets/fluo.png";
    private static readonly CultureInfo Ru = new("ru-RU");

    private readonly SessionManager _sessions;
    private readonly SettingsService _settings;
    private readonly DiscordIpcClient _client = new();
    private readonly object _sync = new();
    private Timer? _timer;
    private string? _lastSignature;
    private DateTime _lastPushUtc = DateTime.MinValue;
    private bool _disposed;

    public bool IsConnected => _client.IsConnected;
    public string StatusText { get; private set; } = "Выключено";
    public event Action? StatusChanged;

    public DiscordPresenceService(SessionManager sessions, SettingsService settings)
    {
        _sessions = sessions;
        _settings = settings;
        _sessions.SessionStarted += _ => TriggerAsync(force: true);
        _sessions.SessionEnded += _ => TriggerAsync(force: true);
        _settings.Changed += () => TriggerAsync(force: true);
    }

    public void Start()
    {
        _timer = new Timer(_ => TriggerAsync(force: false), null, TimeSpan.FromSeconds(2), TimeSpan.FromSeconds(15));
    }

    public void RefreshNow() => TriggerAsync(force: true);

    private string EffectiveClientId
    {
        get
        {
            var custom = _settings.Current.DiscordClientId?.Trim();
            return !string.IsNullOrEmpty(custom) ? custom : DefaultClientId;
        }
    }

    public bool HasClientId => !string.IsNullOrWhiteSpace(EffectiveClientId);

    private void TriggerAsync(bool force)
    {
        if (_disposed) return;
        _ = Task.Run(() => SyncOnce(force));
    }

    private void SyncOnce(bool force)
    {
        lock (_sync)
        {
            if (_disposed) return;
            var s = _settings.Current;

            if (!s.DiscordRpcEnabled)
            {
                if (_client.IsConnected)
                {
                    _client.ClearActivity();
                    _client.Disconnect();
                }
                _lastSignature = null;
                SetStatus("Выключено");
                return;
            }

            var clientId = EffectiveClientId;
            if (string.IsNullOrWhiteSpace(clientId))
            {
                if (_client.IsConnected) _client.Disconnect();
                _lastSignature = null;
                SetStatus("Укажите Discord Application ID в настройках ниже");
                return;
            }

            if (!_client.IsConnected)
            {
                if (!_client.Connect(clientId))
                {
                    _lastSignature = null;
                    SetStatus(_client.LastError ?? "Discord не запущен");
                    return;
                }
                force = true;
            }

            var active = PickActiveSession();
            bool allMode = s.DiscordRpcMode.Equals("All", StringComparison.OrdinalIgnoreCase);

            if (active == null)
            {
                if (!allMode)
                {
                    if (force || _lastSignature != "CLEAR")
                    {
                        if (_client.ClearActivity())
                        {
                            _lastSignature = "CLEAR";
                            SetStatus("Подключено к Discord · ожидание запуска игры");
                        }
                        else
                        {
                            _lastSignature = null;
                            SetStatus(_client.LastError ?? "Discord не запущен");
                        }
                    }
                    return;
                }

                const string menuSig = "MENU";
                if (!force && _lastSignature == menuSig) return;
                var menuAct = new DiscordActivity
                {
                    Type = 0,
                    Details = "В библиотеке",
                    State = "Выбирает визуальную новеллу",
                    Assets = new DiscordAssets { LargeImage = FluoIconUrl, LargeText = "Fluo — Visual Novel Library" },
                };
                if (_client.SetActivity(menuAct))
                {
                    _lastSignature = menuSig;
                    _lastPushUtc = DateTime.UtcNow;
                    SetStatus("Подключено к Discord · в библиотеке");
                }
                else
                {
                    _lastSignature = null;
                    SetStatus(_client.LastError ?? "Discord не запущен");
                }
                return;
            }

            var game = active.Game;
            bool nsfw = s.DiscordHideNsfw && IsNsfwGame(game);
            string title = (!s.DiscordShowGameTitle || nsfw) ? "Визуальная новелла" : Truncate(game.DisplayTitle, 120);

            string? state = null;
            if (s.DiscordShowCharsRead && active.CharsRead > 0)
            {
                var charsStr = active.CharsRead.ToString("N0", Ru);
                var cph = active.CharsPerHour;
                state = cph > 0
                    ? $"Прочитано {charsStr} симв. · {cph.ToString("N0", Ru)} симв/ч"
                    : $"Прочитано {charsStr} симв.";
            }
            else if (active.PauseReason != null)
            {
                state = "На паузе · через Fluo";
            }
            else
            {
                state = "Читает через Fluo";
            }

            // Округляем метку старта с учётом накопленного времени, чтобы Discord показывал реальный прогресс сессии
            long startUnix = DateTimeOffset.UtcNow.ToUnixTimeSeconds() - Math.Max(0, active.DurationSeconds);
            // Для предотвращения лишних обновлений каждый тик округляем старт до 10 секунд, если не было паузы
            long sigCharsBucket = active.CharsRead / 25;
            string sig = $"GAME|{game.Id}|{title}|{state}|{nsfw}|{s.DiscordShowCover}|{s.DiscordShowVndbButton}|{sigCharsBucket}";
            if (!force && sig == _lastSignature && (DateTime.UtcNow - _lastPushUtc).TotalSeconds < 45)
                return;

            string largeImage = FluoIconUrl;
            string largeText = "Fluo";
            string? smallImage = null;
            string? smallText = null;

            if (!nsfw && s.DiscordShowCover && IsValidHttpUrl(game.Meta?.ImageUrl))
            {
                largeImage = game.Meta!.ImageUrl!;
                largeText = title;
                smallImage = FluoIconUrl;
                smallText = "Fluo";
            }

            List<DiscordButton>? buttons = null;
            if (!nsfw && s.DiscordShowVndbButton && !string.IsNullOrWhiteSpace(game.VndbId))
            {
                buttons = new List<DiscordButton>
                {
                    new() { Label = "Открыть в VNDB", Url = $"https://vndb.org/{game.VndbId}" }
                };
            }

            var activity = new DiscordActivity
            {
                Type = 0,
                Name = title,
                Details = title,
                State = state,
                Timestamps = new DiscordTimestamps { Start = startUnix },
                Assets = new DiscordAssets
                {
                    LargeImage = largeImage,
                    LargeText = largeText,
                    SmallImage = smallImage,
                    SmallText = smallText,
                },
                Buttons = buttons,
            };

            if (_client.SetActivity(activity))
            {
                _lastSignature = sig;
                _lastPushUtc = DateTime.UtcNow;
                SetStatus($"Подключено к Discord · «{title}»");
            }
            else
            {
                _lastSignature = null;
                SetStatus(_client.LastError ?? "Discord не запущен");
            }
        }
    }

    private GameSession? PickActiveSession()
    {
        var list = _sessions.Active;
        if (list.Count == 0) return null;
        return list.OrderByDescending(x => x.StartedUtc).First();
    }

    public static bool IsNsfwGame(Game g)
    {
        if (g.Meta != null)
        {
            if (g.Meta.ImageSexual >= 1.0) return true;
            if (g.Meta.AgeRating >= 18) return true;
            if (g.Meta.Tags.Any(t => t.Category == "ero" && t.Rating >= 2.0)) return true;
        }
        if (g.Release?.MinAge >= 18) return true;
        return false;
    }

    private static bool IsValidHttpUrl(string? url) =>
        !string.IsNullOrWhiteSpace(url)
        && (url.StartsWith("https://", StringComparison.OrdinalIgnoreCase)
            || url.StartsWith("http://", StringComparison.OrdinalIgnoreCase));

    private static string Truncate(string s, int max) =>
        s.Length <= max ? s : s[..(max - 1)] + "…";

    private void SetStatus(string text)
    {
        if (StatusText == text) return;
        StatusText = text;
        StatusChanged?.Invoke();
    }

    public void Dispose()
    {
        lock (_sync)
        {
            if (_disposed) return;
            _disposed = true;
            _timer?.Dispose();
            _timer = null;
            try { if (_client.IsConnected) _client.ClearActivity(); } catch { }
            _client.Dispose();
        }
    }
}

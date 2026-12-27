using System.Net.WebSockets;
using System.Text;
using Fluo.Core.Settings;

namespace Fluo.Core.Reading;

/// <summary>
/// Встроенный трекер чтения Fluo (аналог ExStatic внутри приложения — без установки сторонних плагинов).
/// Принимает текст из трёх источников:
/// 1) Буфер обмена (Textractor, LunaTranslator, Agent, OCR — работает сразу);
/// 2) Встроенный WebSocket-клиент (подключение к texthooker / Agent / LunaTranslator WebSocket);
/// 3) Встроенный локальный WebSocket-сервер (совместимость с ExStatic/Tadoku и Textractor WebSocket Sender).
/// </summary>
public sealed class ReadingTrackerService : IDisposable
{
    private readonly SettingsService _settings;
    private readonly object _sync = new();

    private LocalWebSocketServer? _server;
    private int _serverPort;

    private CancellationTokenSource? _clientCts;
    private Task? _clientTask;
    private string? _clientUrl;

    private string? _lastClipText;
    private DateTime _lastClipUtc;
    private string? _lastWsText;
    private DateTime _lastWsUtc;
    private bool _disposed;

    public bool IsServerListening => _server?.IsListening == true;
    public int ServerClients => _server?.ConnectedClients ?? 0;
    public bool IsClientConnected { get; private set; }
    public string? ServerStatusText { get; private set; }
    public string? ClientStatusText { get; private set; }

    public event Action<ReadingUpdate>? UpdateReceived;
    public event Action? StatusChanged;

    public ReadingTrackerService(SettingsService settings)
    {
        _settings = settings;
        _settings.Changed += ApplySettings;
    }

    public bool IsTrackingActive
    {
        get
        {
            var s = _settings.Current;
            return s.PlaytimeTrackingMode.Equals("Reading", StringComparison.OrdinalIgnoreCase)
                   || s.ReadingTrackInClassicMode;
        }
    }

    public void Start() => ApplySettings();

    public void ApplySettings()
    {
        lock (_sync)
        {
            if (_disposed) return;
            var s = _settings.Current;
            bool active = IsTrackingActive;

            // 1. Локальный WebSocket-сервер
            bool wantServer = active && s.ReadingTrackWebSocketServer;
            int port = Math.Clamp(s.ReadingWebSocketPort, 1024, 65535);
            if (wantServer)
            {
                if (_server == null || _serverPort != port || !_server.IsListening)
                {
                    _server?.Dispose();
                    _serverPort = port;
                    _server = new LocalWebSocketServer(port, msg => OnWebSocketText(msg, "ws-server"), status =>
                    {
                        ServerStatusText = status;
                        StatusChanged?.Invoke();
                    });
                    _server.Start();
                }
            }
            else if (_server != null)
            {
                _server.Dispose();
                _server = null;
                ServerStatusText = "Выключен";
            }

            // 2. WebSocket-клиент (texthooker / Agent / LunaTranslator)
            bool wantClient = active && s.ReadingTrackWebSocketClient && !string.IsNullOrWhiteSpace(s.ReadingWebSocketUrl);
            var url = s.ReadingWebSocketUrl?.Trim();
            if (wantClient)
            {
                if (_clientCts == null || !string.Equals(_clientUrl, url, StringComparison.OrdinalIgnoreCase))
                {
                    StopClientLocked();
                    _clientUrl = url;
                    _clientCts = new CancellationTokenSource();
                    var ct = _clientCts.Token;
                    _clientTask = Task.Run(() => ClientLoopAsync(url!, ct), ct);
                }
            }
            else
            {
                StopClientLocked();
                ClientStatusText = "Выключен";
            }
        }
        StatusChanged?.Invoke();
    }

    /// <summary>Вызывается из UI-слоя при обновлении буфера обмена (WM_CLIPBOARDUPDATE).</summary>
    public void FeedClipboardText(string? text)
    {
        var s = _settings.Current;
        if (!IsTrackingActive || !s.ReadingTrackClipboard) return;
        if (!TextStatsCounter.IsLikelyClipboardNovelText(text)) return;

        var trimmed = text!.Trim();
        var now = DateTime.UtcNow;
        lock (_sync)
        {
            if (string.Equals(_lastClipText, trimmed, StringComparison.Ordinal) && (now - _lastClipUtc).TotalSeconds < 3)
                return;
            _lastClipText = trimmed;
            _lastClipUtc = now;
        }

        int chars = TextStatsCounter.CountChars(trimmed, s.ReadingIgnorePunctuation);
        if (chars <= 0) return;
        UpdateReceived?.Invoke(new ReadingUpdate(chars, 1, null, null, false, "clipboard"));
    }

    private void OnWebSocketText(string raw, string source)
    {
        var s = _settings.Current;
        if (!IsTrackingActive) return;

        var trimmed = raw.Trim();
        if (trimmed.Length == 0) return;
        var now = DateTime.UtcNow;
        lock (_sync)
        {
            // Для ExStatic JSON разрешаем повторные тики, для текстовых строк отсекаем дубликаты подряд
            if (!trimmed.StartsWith('{')
                && string.Equals(_lastWsText, trimmed, StringComparison.Ordinal)
                && (now - _lastWsUtc).TotalSeconds < 2)
                return;
            _lastWsText = trimmed;
            _lastWsUtc = now;
        }

        var upd = TextStatsCounter.ParseWebSocketMessage(trimmed, s.ReadingIgnorePunctuation, source);
        if (upd != null) UpdateReceived?.Invoke(upd);
    }

    private async Task ClientLoopAsync(string url, CancellationToken ct)
    {
        if (!Uri.TryCreate(url, UriKind.Absolute, out var uri) || (uri.Scheme != "ws" && uri.Scheme != "wss"))
        {
            IsClientConnected = false;
            ClientStatusText = "Некорректный адрес WebSocket";
            StatusChanged?.Invoke();
            return;
        }

        var buf = new byte[16 * 1024];
        while (!ct.IsCancellationRequested)
        {
            using var ws = new ClientWebSocket();
            try
            {
                ClientStatusText = $"Ожидание {url}…";
                StatusChanged?.Invoke();
                await ws.ConnectAsync(uri, ct);
                IsClientConnected = true;
                ClientStatusText = $"Подключено к {url}";
                StatusChanged?.Invoke();
                Log.Info($"Reading WS client: подключено к {url}");

                using var ms = new MemoryStream();
                while (ws.State == WebSocketState.Open && !ct.IsCancellationRequested)
                {
                    ms.SetLength(0);
                    WebSocketReceiveResult res;
                    do
                    {
                        res = await ws.ReceiveAsync(buf, ct);
                        if (res.MessageType == WebSocketMessageType.Close) break;
                        if (res.Count > 0 && ms.Length + res.Count <= 512 * 1024)
                            ms.Write(buf, 0, res.Count);
                    } while (!res.EndOfMessage);

                    if (res.MessageType == WebSocketMessageType.Close) break;
                    if (res.MessageType == WebSocketMessageType.Text && ms.Length > 0)
                    {
                        var text = Encoding.UTF8.GetString(ms.GetBuffer(), 0, (int)ms.Length);
                        OnWebSocketText(text, "ws-client");
                    }
                }
            }
            catch (OperationCanceledException) { break; }
            catch
            {
                // Тихо ждём запуска Textractor / Agent / LunaTranslator
            }

            if (IsClientConnected)
            {
                IsClientConnected = false;
                ClientStatusText = $"Отключено от {url}, повтор…";
                StatusChanged?.Invoke();
            }

            try { await Task.Delay(5000, ct); } catch (OperationCanceledException) { break; }
        }
        IsClientConnected = false;
    }

    public string BuildStatusSummary()
    {
        var s = _settings.Current;
        if (!IsTrackingActive) return "Отслеживание текста выключено.";
        var parts = new List<string>();
        if (s.ReadingTrackClipboard) parts.Add("Буфер обмена: активен");
        if (s.ReadingTrackWebSocketServer)
            parts.Add($"WS-сервер (:{s.ReadingWebSocketPort}): {(IsServerListening ? (ServerClients > 0 ? $"подключено {ServerClients}" : "ожидание") : "ошибка запуска")}");
        if (s.ReadingTrackWebSocketClient)
            parts.Add($"WS-клиент: {(IsClientConnected ? "подключён" : "ожидание " + s.ReadingWebSocketUrl)}");
        return parts.Count > 0 ? string.Join(" · ", parts) : "Источники текста не выбраны.";
    }

    private void StopClientLocked()
    {
        try { _clientCts?.Cancel(); } catch { }
        _clientCts?.Dispose();
        _clientCts = null;
        _clientUrl = null;
        IsClientConnected = false;
    }

    public void Dispose()
    {
        lock (_sync)
        {
            if (_disposed) return;
            _disposed = true;
            _settings.Changed -= ApplySettings;
            _server?.Dispose();
            _server = null;
            StopClientLocked();
        }
    }
}

using System.Buffers.Binary;
using System.IO.Pipes;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Fluo.Core.Discord;

/// <summary>Данные активности для Discord Rich Presence (SET_ACTIVITY).</summary>
public sealed class DiscordActivity
{
    [JsonPropertyName("type")]
    public int Type { get; set; } = 0; // 0 = Playing

    [JsonPropertyName("name")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Name { get; set; }

    [JsonPropertyName("details")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Details { get; set; }

    [JsonPropertyName("state")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? State { get; set; }

    [JsonPropertyName("timestamps")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public DiscordTimestamps? Timestamps { get; set; }

    [JsonPropertyName("assets")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public DiscordAssets? Assets { get; set; }

    [JsonPropertyName("buttons")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<DiscordButton>? Buttons { get; set; }
}

public sealed class DiscordTimestamps
{
    [JsonPropertyName("start")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public long? Start { get; set; }
}

public sealed class DiscordAssets
{
    [JsonPropertyName("large_image")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? LargeImage { get; set; }

    [JsonPropertyName("large_text")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? LargeText { get; set; }

    [JsonPropertyName("small_image")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SmallImage { get; set; }

    [JsonPropertyName("small_text")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? SmallText { get; set; }
}

public sealed class DiscordButton
{
    [JsonPropertyName("label")]
    public string Label { get; set; } = "";

    [JsonPropertyName("url")]
    public string Url { get; set; } = "";
}

/// <summary>
/// Минимальный встроенный клиент Discord IPC через именованные каналы Windows (\\.\pipe\discord-ipc-0..9).
/// Работает без внешних библиотек, потокобезопасен, никогда не блокирует UI.
/// </summary>
public sealed class DiscordIpcClient : IDisposable
{
    private const int OpHandshake = 0;
    private const int OpFrame = 1;
    private const int OpClose = 2;
    private const int OpPing = 3;
    private const int OpPong = 4;

    private static readonly JsonSerializerOptions JsonOpts = new()
    {
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };

    private readonly object _sync = new();
    private NamedPipeClientStream? _pipe;
    private string? _connectedClientId;

    public bool IsConnected => _pipe is { IsConnected: true };
    public string? LastError { get; private set; }

    public bool Connect(string clientId, int timeoutMs = 1200)
    {
        lock (_sync)
        {
            if (string.IsNullOrWhiteSpace(clientId))
            {
                LastError = "Не указан Discord Application ID";
                return false;
            }
            if (IsConnected && string.Equals(_connectedClientId, clientId, StringComparison.Ordinal))
                return true;

            DisconnectLocked();

            for (int i = 0; i < 10; i++)
            {
                NamedPipeClientStream? pipe = null;
                try
                {
                    pipe = new NamedPipeClientStream(".", $"discord-ipc-{i}", PipeDirection.InOut, PipeOptions.Asynchronous);
                    pipe.Connect(timeoutMs);

                    var handshake = JsonSerializer.Serialize(new { v = 1, client_id = clientId.Trim() });
                    WriteFrame(pipe, OpHandshake, handshake);
                    var (op, resp) = ReadFrame(pipe);
                    if (op == OpClose)
                    {
                        LastError = ExtractCloseReason(resp) ?? "Discord отклонил подключение (проверьте Application ID)";
                        pipe.Dispose();
                        return false;
                    }
                    if (op == OpFrame && resp.Contains("\"READY\"", StringComparison.Ordinal))
                    {
                        _pipe = pipe;
                        _connectedClientId = clientId.Trim();
                        LastError = null;
                        Log.Info($"Discord RPC: подключено к discord-ipc-{i}");
                        return true;
                    }
                    pipe.Dispose();
                }
                catch
                {
                    try { pipe?.Dispose(); } catch { }
                }
            }

            LastError = "Discord не запущен";
            return false;
        }
    }

    public bool SetActivity(DiscordActivity? activity)
    {
        lock (_sync)
        {
            if (_pipe is not { IsConnected: true }) return false;
            try
            {
                var payload = new
                {
                    cmd = "SET_ACTIVITY",
                    args = new
                    {
                        pid = Environment.ProcessId,
                        activity,
                    },
                    nonce = Guid.NewGuid().ToString("N"),
                };
                var json = JsonSerializer.Serialize(payload, JsonOpts);
                WriteFrame(_pipe, OpFrame, json);

                // Читаем ответ (игнорируем возможный ping)
                for (int tries = 0; tries < 3; tries++)
                {
                    var (op, resp) = ReadFrame(_pipe);
                    if (op == OpPing) { WriteFrame(_pipe, OpPong, resp); continue; }
                    if (op == OpClose)
                    {
                        LastError = ExtractCloseReason(resp) ?? "Соединение с Discord закрыто";
                        DisconnectLocked();
                        return false;
                    }
                    if (resp.Contains("\"ERROR\"", StringComparison.Ordinal))
                    {
                        LastError = ExtractErrorMessage(resp) ?? "Ошибка обновления статуса Discord";
                        Log.Warn("Discord RPC SET_ACTIVITY error: " + resp);
                        return false;
                    }
                    LastError = null;
                    return true;
                }
                return true;
            }
            catch (Exception ex)
            {
                LastError = "Соединение с Discord прервано";
                Log.Warn("Discord RPC SetActivity: " + ex.Message);
                DisconnectLocked();
                return false;
            }
        }
    }

    public bool ClearActivity() => SetActivity(null);

    public void Disconnect()
    {
        lock (_sync) DisconnectLocked();
    }

    private void DisconnectLocked()
    {
        if (_pipe != null)
        {
            try
            {
                if (_pipe.IsConnected) WriteFrame(_pipe, OpClose, "{}");
            }
            catch { }
            try { _pipe.Dispose(); } catch { }
            _pipe = null;
        }
        _connectedClientId = null;
    }

    private static void WriteFrame(Stream stream, int opcode, string json)
    {
        var body = Encoding.UTF8.GetBytes(json);
        var buf = new byte[8 + body.Length];
        BinaryPrimitives.WriteInt32LittleEndian(buf.AsSpan(0, 4), opcode);
        BinaryPrimitives.WriteInt32LittleEndian(buf.AsSpan(4, 4), body.Length);
        Buffer.BlockCopy(body, 0, buf, 8, body.Length);
        using var cts = new CancellationTokenSource(3000);
        stream.WriteAsync(buf, 0, buf.Length, cts.Token).GetAwaiter().GetResult();
        stream.FlushAsync(cts.Token).GetAwaiter().GetResult();
    }

    private static (int opcode, string json) ReadFrame(Stream stream)
    {
        var header = new byte[8];
        ReadExact(stream, header, 8);
        int op = BinaryPrimitives.ReadInt32LittleEndian(header.AsSpan(0, 4));
        int len = BinaryPrimitives.ReadInt32LittleEndian(header.AsSpan(4, 4));
        if (len < 0 || len > 1024 * 1024) throw new IOException($"Invalid Discord IPC frame length: {len}");
        if (len == 0) return (op, "");
        var body = new byte[len];
        ReadExact(stream, body, len);
        return (op, Encoding.UTF8.GetString(body));
    }

    private static void ReadExact(Stream stream, byte[] buffer, int count)
    {
        int read = 0;
        using var cts = new CancellationTokenSource(3000);
        while (read < count)
        {
            int n = stream.ReadAsync(buffer, read, count - read, cts.Token).GetAwaiter().GetResult();
            if (n <= 0) throw new EndOfStreamException("Discord IPC pipe closed");
            read += n;
        }
    }

    private static string? ExtractCloseReason(string json)
    {
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.TryGetProperty("message", out var msg)) return msg.GetString();
        }
        catch { }
        return null;
    }

    private static string? ExtractErrorMessage(string json)
    {
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.TryGetProperty("data", out var d) && d.TryGetProperty("message", out var msg))
                return msg.GetString();
        }
        catch { }
        return null;
    }

    public void Dispose() => Disconnect();
}

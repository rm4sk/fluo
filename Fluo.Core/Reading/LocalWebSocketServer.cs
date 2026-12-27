using System.Net;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;

namespace Fluo.Core.Reading;

/// <summary>
/// Лёгкий встроенный RFC 6455 WebSocket-сервер на 127.0.0.1 без внешних зависимостей и без прав администратора.
/// Принимает подключения от Textractor WebSocket / ExStatic-совместимых расширений и локальных хукеров.
/// </summary>
public sealed class LocalWebSocketServer : IDisposable
{
    private const string WsMagic = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    private readonly int _port;
    private readonly Action<string> _onMessage;
    private readonly Action<string>? _onStatusChanged;
    private CancellationTokenSource? _cts;
    private TcpListener? _listener;
    private Task? _loopTask;
    private int _clientCount;

    public bool IsListening { get; private set; }
    public int ConnectedClients => Volatile.Read(ref _clientCount);
    public string? LastError { get; private set; }

    public LocalWebSocketServer(int port, Action<string> onMessage, Action<string>? onStatusChanged = null)
    {
        _port = port;
        _onMessage = onMessage;
        _onStatusChanged = onStatusChanged;
    }

    public bool Start()
    {
        Stop();
        try
        {
            _cts = new CancellationTokenSource();
            _listener = new TcpListener(IPAddress.Loopback, _port);
            _listener.Start();
            IsListening = true;
            LastError = null;
            _loopTask = Task.Run(() => AcceptLoopAsync(_cts.Token));
            _onStatusChanged?.Invoke($"Слушает ws://127.0.0.1:{_port}");
            Log.Info($"Reading WS server: запущен на ws://127.0.0.1:{_port}");
            return true;
        }
        catch (Exception ex)
        {
            IsListening = false;
            LastError = ex.Message;
            Log.Warn($"Reading WS server (порт {_port}): {ex.Message}");
            _onStatusChanged?.Invoke($"Порт {_port} занят: {ex.Message}");
            Stop();
            return false;
        }
    }

    public void Stop()
    {
        IsListening = false;
        try { _cts?.Cancel(); } catch { }
        try { _listener?.Stop(); } catch { }
        _listener = null;
        _cts?.Dispose();
        _cts = null;
    }

    private async Task AcceptLoopAsync(CancellationToken ct)
    {
        var listener = _listener;
        if (listener == null) return;
        while (!ct.IsCancellationRequested)
        {
            TcpClient client;
            try { client = await listener.AcceptTcpClientAsync(ct); }
            catch (OperationCanceledException) { break; }
            catch (ObjectDisposedException) { break; }
            catch (SocketException) { if (ct.IsCancellationRequested) break; await Task.Delay(250, ct); continue; }
            catch { break; }

            _ = Task.Run(() => HandleClientAsync(client, ct), ct);
        }
    }

    private async Task HandleClientAsync(TcpClient client, CancellationToken ct)
    {
        using (client)
        {
            client.NoDelay = true;
            using var stream = client.GetStream();
            if (!await PerformHandshakeAsync(stream, ct)) return;

            var count = Interlocked.Increment(ref _clientCount);
            _onStatusChanged?.Invoke($"Подключено клиентов: {count}");
            try
            {
                await ReadFramesAsync(stream, ct);
            }
            catch (OperationCanceledException) { }
            catch (IOException) { }
            catch (Exception ex) { Log.Warn("Reading WS client: " + ex.Message); }
            finally
            {
                var left = Interlocked.Decrement(ref _clientCount);
                _onStatusChanged?.Invoke(left > 0 ? $"Подключено клиентов: {left}" : $"Слушает ws://127.0.0.1:{_port}");
            }
        }
    }

    private static async Task<bool> PerformHandshakeAsync(NetworkStream stream, CancellationToken ct)
    {
        var buf = new byte[4096];
        int total = 0;
        string headers = "";
        while (total < buf.Length)
        {
            int n = await stream.ReadAsync(buf.AsMemory(total, buf.Length - total), ct);
            if (n <= 0) return false;
            total += n;
            headers = Encoding.ASCII.GetString(buf, 0, total);
            if (headers.Contains("\r\n\r\n", StringComparison.Ordinal)) break;
        }

        string? key = null;
        foreach (var line in headers.Split("\r\n"))
        {
            if (line.StartsWith("Sec-WebSocket-Key:", StringComparison.OrdinalIgnoreCase))
            {
                key = line["Sec-WebSocket-Key:".Length..].Trim();
                break;
            }
        }
        if (string.IsNullOrEmpty(key)) return false;

        var accept = Convert.ToBase64String(SHA1.HashData(Encoding.ASCII.GetBytes(key + WsMagic)));
        var resp = $"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n";
        var respBytes = Encoding.ASCII.GetBytes(resp);
        await stream.WriteAsync(respBytes, ct);
        await stream.FlushAsync(ct);
        return true;
    }

    private async Task ReadFramesAsync(NetworkStream stream, CancellationToken ct)
    {
        var header = new byte[2];
        var extLen = new byte[8];
        var mask = new byte[4];
        using var fragmented = new MemoryStream();
        int fragOpcode = 0;

        while (!ct.IsCancellationRequested)
        {
            if (!await ReadExactAsync(stream, header, 2, ct)) break;
            bool fin = (header[0] & 0x80) != 0;
            int opcode = header[0] & 0x0F;
            bool masked = (header[1] & 0x80) != 0;
            long payloadLen = header[1] & 0x7F;

            if (payloadLen == 126)
            {
                if (!await ReadExactAsync(stream, extLen, 2, ct)) break;
                payloadLen = (extLen[0] << 8) | extLen[1];
            }
            else if (payloadLen == 127)
            {
                if (!await ReadExactAsync(stream, extLen, 8, ct)) break;
                payloadLen = 0;
                for (int i = 0; i < 8; i++) payloadLen = (payloadLen << 8) | extLen[i];
            }

            // Ограничение размера кадра (512 КБ достаточно с большим запасом)
            if (payloadLen < 0 || payloadLen > 512 * 1024) break;
            if (masked && !await ReadExactAsync(stream, mask, 4, ct)) break;

            var payload = payloadLen == 0 ? Array.Empty<byte>() : new byte[payloadLen];
            if (payloadLen > 0 && !await ReadExactAsync(stream, payload, (int)payloadLen, ct)) break;
            if (masked)
            {
                for (int i = 0; i < payload.Length; i++)
                    payload[i] ^= mask[i & 3];
            }

            if (opcode == 0x8) // Close
            {
                try { await SendFrameAsync(stream, 0x8, Array.Empty<byte>(), ct); } catch { }
                break;
            }
            if (opcode == 0x9) // Ping -> Pong
            {
                await SendFrameAsync(stream, 0xA, payload, ct);
                continue;
            }
            if (opcode == 0xA) continue; // Pong

            if (opcode == 0x1 || opcode == 0x2)
            {
                fragmented.SetLength(0);
                fragOpcode = opcode;
                if (payload.Length > 0) fragmented.Write(payload, 0, payload.Length);
            }
            else if (opcode == 0x0 && fragOpcode != 0)
            {
                if (payload.Length > 0) fragmented.Write(payload, 0, payload.Length);
            }
            else continue;

            if (fin && fragOpcode == 0x1)
            {
                var text = Encoding.UTF8.GetString(fragmented.GetBuffer(), 0, (int)fragmented.Length);
                fragmented.SetLength(0);
                fragOpcode = 0;
                try { _onMessage(text); } catch (Exception ex) { Log.Warn("Reading WS onMessage: " + ex.Message); }
            }
        }
    }

    private static async Task SendFrameAsync(NetworkStream stream, byte opcode, byte[] payload, CancellationToken ct)
    {
        var head = new byte[payload.Length < 126 ? 2 : 4];
        head[0] = (byte)(0x80 | (opcode & 0x0F));
        if (payload.Length < 126)
        {
            head[1] = (byte)payload.Length;
        }
        else
        {
            head[1] = 126;
            head[2] = (byte)((payload.Length >> 8) & 0xFF);
            head[3] = (byte)(payload.Length & 0xFF);
        }
        await stream.WriteAsync(head, ct);
        if (payload.Length > 0) await stream.WriteAsync(payload, ct);
        await stream.FlushAsync(ct);
    }

    private static async Task<bool> ReadExactAsync(NetworkStream stream, byte[] buffer, int count, CancellationToken ct)
    {
        int read = 0;
        while (read < count)
        {
            int n = await stream.ReadAsync(buffer.AsMemory(read, count - read), ct);
            if (n <= 0) return false;
            read += n;
        }
        return true;
    }

    public void Dispose() => Stop();
}

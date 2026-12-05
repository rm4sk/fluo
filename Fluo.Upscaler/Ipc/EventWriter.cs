using System.Text.Json;

namespace Fluo.Upscaler.Ipc;

// Writes one JSON object per line to stdout (UTF-8, '\n'). Thread-safe.
internal sealed class EventWriter
{
    private static EventWriter? s_instance;
    private readonly Stream _out;
    private readonly object _lock = new();
    private bool _broken;

    public EventWriter()
    {
        _out = Console.OpenStandardOutput();
        s_instance = this;
    }

    public void Write(Action<Utf8JsonWriter> body)
    {
        lock (_lock)
        {
            if (_broken) return;
            try
            {
                using var ms = new MemoryStream(256);
                using (var w = new Utf8JsonWriter(ms))
                {
                    w.WriteStartObject();
                    body(w);
                    w.WriteEndObject();
                }
                ms.WriteByte((byte)'\n');
                _out.Write(ms.GetBuffer(), 0, (int)ms.Length);
                _out.Flush();
            }
            catch (Exception ex)
            {
                _broken = true; // parent gone / pipe closed
                Log.Warn("stdout write failed: " + ex.Message);
            }
        }
    }

    public void Simple(string evt) => Write(w => w.WriteString("event", evt));

    public void Error(string message, bool fatal) => Write(w =>
    {
        w.WriteString("event", "error");
        w.WriteString("message", message);
        w.WriteBoolean("fatal", fatal);
    });

    public void LogEvent(string level, string message) => Write(w =>
    {
        w.WriteString("event", "log");
        w.WriteString("level", level);
        w.WriteString("message", message);
    });

    public static void TryWriteFatal(string message) => s_instance?.Error(message, true);
}

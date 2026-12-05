using System.Collections.Concurrent;
using System.Text;

namespace Fluo.Upscaler.Ipc;

// Reads JSON command lines from stdin on a background thread and hands them to the render/message thread.
internal sealed class StdinReader : IDisposable
{
    private readonly ConcurrentQueue<string> _queue = new();
    private readonly AutoResetEvent _event = new(false);
    private readonly Thread _thread;
    private volatile bool _eof;

    public IntPtr EventHandle => _event.SafeWaitHandle.DangerousGetHandle();
    public bool Eof => _eof && _queue.IsEmpty;

    public StdinReader()
    {
        _thread = new Thread(ReadLoop) { IsBackground = true, Name = "StdinReader" };
        _thread.Start();
    }

    private void ReadLoop()
    {
        try
        {
            using var reader = new StreamReader(Console.OpenStandardInput(), new UTF8Encoding(false), false, 4096);
            while (true)
            {
                var line = reader.ReadLine();
                if (line == null) break;
                if (line.Length == 0) continue;
                _queue.Enqueue(line);
                SafeSet();
            }
        }
        catch (Exception ex) { Log.Warn("stdin read failed: " + ex.Message); }
        _eof = true;
        SafeSet();
    }

    private void SafeSet() { try { _event.Set(); } catch { } }

    public bool TryDequeue(out string line) => _queue.TryDequeue(out line!);

    public void Dispose()
    {
        // The thread is a background thread blocked in ReadLine; it dies with the process.
    }
}

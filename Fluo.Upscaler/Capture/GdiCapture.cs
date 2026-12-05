using System.Runtime.InteropServices;
using Fluo.Upscaler.Graphics;
using Fluo.Upscaler.Native;
using Vortice.Direct3D11;

namespace Fluo.Upscaler.Capture;

// Fallback capture: PrintWindow(PW_CLIENTONLY | PW_RENDERFULLCONTENT) into a 32-bit DIB on a background
// thread at <= ~60 fps. Unchanged images are not reported as new frames (honest captureFps, no wasted renders).
internal sealed class GdiCapture : ICaptureSource
{
    private readonly GpuDevice _gpu;
    private readonly IntPtr _hwnd;
    private readonly SourceTexture _src;
    private readonly AutoResetEvent _frameEvent = new(false);
    private readonly object _lock = new();
    private readonly Thread? _thread;
    private volatile bool _stop;
    private byte[]? _latest; private int _latestW, _latestH; private bool _hasNew;
    private volatile bool _closed;

    // DIB state (capture thread only)
    private IntPtr _memDc, _dib, _oldBmp, _bits; private int _dibW, _dibH;
    private byte[]? _prev;

    public string Method => "gdi";
    public IntPtr FrameEventHandle => _frameEvent.SafeWaitHandle.DangerousGetHandle();
    public ID3D11Texture2D? Texture => _src.Texture;
    public ID3D11ShaderResourceView? Srv => _src.Srv;
    public int Width => _src.Width;
    public int Height => _src.Height;
    public bool SourceClosed => _closed;
    public bool Paused { get; set; }
    public double MaxFps { get; set; } = 60;

    public GdiCapture(GpuDevice gpu, IntPtr hwnd, bool startThread = true)
    {
        _gpu = gpu;
        _hwnd = hwnd;
        _src = new SourceTexture(gpu);
        if (!Win32.IsWindow(hwnd)) throw new ArgumentException("Invalid window handle");
        if (startThread)
        {
            _thread = new Thread(ThreadMain) { IsBackground = true, Name = "GdiCapture", Priority = ThreadPriority.AboveNormal };
            _thread.Start();
        }
    }

    private void ThreadMain()
    {
        using var timer = new HighResTimer();
        var sw = System.Diagnostics.Stopwatch.StartNew();
        double next = 0;
        try
        {
            while (!_stop)
            {
                if (!Win32.IsWindow(_hwnd)) { _closed = true; _frameEvent.Set(); break; }
                if (!Paused && !Win32.IsIconic(_hwnd))
                {
                    try { GrabOnce(); } catch (Exception ex) { Log.Warn("GDI capture: " + ex.Message); }
                }
                double interval = Paused ? 100 : 1000.0 / Math.Max(1, MaxFps);
                next += interval;
                double now = sw.Elapsed.TotalMilliseconds;
                if (next < now) next = now; // don't try to catch up
                double wait = next - now;
                if (wait > 0.5) timer.Sleep(wait);
            }
        }
        catch (Exception ex) { if (!_stop) Log.Warn("GDI capture thread: " + ex.Message); }
        finally { ReleaseDib(); }
    }

    // Grabs the client area; returns true if the image changed.
    public bool GrabOnce()
    {
        if (!Win32.GetClientRect(_hwnd, out var rc) || rc.Width <= 0 || rc.Height <= 0) return false;
        int w = rc.Width, h = rc.Height;
        EnsureDib(w, h);
        if (!Win32.PrintWindow(_hwnd, _memDc, Win32.PW_CLIENTONLY | Win32.PW_RENDERFULLCONTENT))
        {
            if (!Win32.PrintWindow(_hwnd, _memDc, Win32.PW_CLIENTONLY)) return false;
        }
        Win32.GdiFlush();
        int len = w * h * 4;
        unsafe
        {
            var span = new ReadOnlySpan<byte>((void*)_bits, len);
            if (_prev != null && _prev.Length == len && span.SequenceEqual(_prev)) return false;
            if (_prev == null || _prev.Length != len) _prev = new byte[len];
            span.CopyTo(_prev);
        }
        lock (_lock)
        {
            if (_latest == null || _latest.Length != len) _latest = new byte[len];
            Buffer.BlockCopy(_prev, 0, _latest, 0, len);
            _latestW = w; _latestH = h; _hasNew = true;
        }
        _frameEvent.Set();
        return true;
    }

    private void EnsureDib(int w, int h)
    {
        if (_memDc != IntPtr.Zero && w == _dibW && h == _dibH) return;
        ReleaseDib();
        var screen = Win32.GetDC(IntPtr.Zero);
        _memDc = Win32.CreateCompatibleDC(screen);
        Win32.ReleaseDC(IntPtr.Zero, screen);
        var bmi = new BITMAPINFOHEADER { biSize = (uint)Marshal.SizeOf<BITMAPINFOHEADER>(), biWidth = w, biHeight = -h, biPlanes = 1, biBitCount = 32 };
        _dib = Win32.CreateDIBSection(_memDc, ref bmi, 0, out _bits, IntPtr.Zero, 0);
        if (_dib == IntPtr.Zero) { ReleaseDib(); throw new InvalidOperationException("CreateDIBSection failed"); }
        _oldBmp = Win32.SelectObject(_memDc, _dib);
        _dibW = w; _dibH = h;
        _prev = null;
    }

    private void ReleaseDib()
    {
        if (_memDc != IntPtr.Zero)
        {
            if (_oldBmp != IntPtr.Zero) Win32.SelectObject(_memDc, _oldBmp);
            Win32.DeleteDC(_memDc);
        }
        if (_dib != IntPtr.Zero) Win32.DeleteObject(_dib);
        _memDc = _dib = _oldBmp = _bits = IntPtr.Zero; _dibW = _dibH = 0;
    }

    public bool Poll()
    {
        byte[]? data; int w, h;
        lock (_lock)
        {
            if (!_hasNew || _latest == null) return false;
            _hasNew = false;
            data = _latest; w = _latestW; h = _latestH;
            _src.Ensure(w, h);
            unsafe
            {
                fixed (byte* p = data)
                    _gpu.Context.UpdateSubresource(_src.Texture!, 0, null, (IntPtr)p, (uint)(w * 4), (uint)(w * h * 4));
            }
        }
        return true;
    }

    public void Dispose()
    {
        _stop = true;
        if (_thread != null) { if (!_thread.Join(2000)) Log.Warn("GDI capture thread did not stop in time"); }
        else ReleaseDib();
        _src.Dispose();
        _frameEvent.Dispose();
    }
}

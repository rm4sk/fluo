using System.Diagnostics;
using Fluo.Upscaler.Capture;
using Fluo.Upscaler.Cursor;
using Fluo.Upscaler.Effects;
using Fluo.Upscaler.Graphics;
using Fluo.Upscaler.Native;
using Fluo.Upscaler.Output;
using Fluo.Upscaler.Rendering;

namespace Fluo.Upscaler.Session;

// One active scaling of one game window onto its monitor. Everything runs on the thread that owns the
// output window (the host's message loop thread); Tick() is called whenever a frame/cursor/command/timer wakes it.
internal sealed class ScalingSession : IDisposable
{
    private readonly GpuDevice _gpu;
    private readonly ISessionEvents _events;
    private SessionOptions _opt;
    private readonly uint _gamePid;
    private static readonly uint OurPid = (uint)Environment.ProcessId;

    private ICaptureSource? _capture;
    private OutputWindow? _window;
    private Presenter? _presenter;
    private Compositor? _compositor;
    private CursorManager? _cursor;
    private EffectPipeline? _pipeline;

    private RECT _monitor;               // screen coords
    private string _monitorDevice = "";
    private double _monitorHz = 60;
    private RECT _client;                // game client rect, screen coords
    private RECT _box, _dst;             // surface coords (relative to monitor)
    private bool _paused;
    private string _pauseReason = "";
    private bool _needRender, _needCompose;
    private bool _hasFrame;
    private IntPtr _lastFg;
    private bool _fgDesktopOtherMonitor;
    private long _lastTopmostTick;
    private CursorManager.Snapshot _lastCursor;
    private List<RECT> _exclusions = new();

    // stats
    private readonly Stopwatch _statsClock = Stopwatch.StartNew();
    private int _captureFrames, _presents;
    private double _frameTimeAccum; private int _frameTimeCount;

    public ScalingSession(GpuDevice gpu, SessionOptions opt, ISessionEvents events)
    {
        _gpu = gpu;
        _opt = opt.Clone();
        _events = events;
        _gamePid = Win32.GetWindowPid(opt.Hwnd);
    }

    public bool Paused => _paused;
    public IntPtr FrameEventHandle => _capture?.FrameEventHandle ?? IntPtr.Zero;
    public string Algorithm => _opt.Algorithm;

    // Interval for the next wake-up when nothing else happens (cursor polling at monitor rate when drawing it, fast polling when outside so re-entry is instant).
    public double WaitMs => _paused ? 100 : (_cursor != null && _cursor.IsCaptured ? Math.Max(2.0, 1000.0 / _monitorHz) : (_cursor != null && _cursor.NeedsPolling ? 16 : 50));

    public SessionInfo Start()
    {
        var hwnd = _opt.Hwnd;
        if (!Win32.IsWindow(hwnd)) throw new SessionStopException("sourceClosed", "Source window does not exist");
        if (!Win32.TryGetClientScreenRect(hwnd, out _client) || _client.IsEmpty)
        {
            if (Win32.IsIconic(hwnd)) throw new SessionStopException("sourceMinimized", "Source window is minimized");
            throw new SessionStopException("error", "Source window has an empty client area");
        }
        if (!Win32.TryGetMonitor(hwnd, out _monitor, out _monitorDevice)) throw new SessionStopException("error", "Cannot determine monitor");
        if (_client.Width >= _monitor.Width && _client.Height >= _monitor.Height)
            throw new SessionStopException("sourceTooLarge", "Source client area is not smaller than the monitor");
        _monitorHz = Win32.GetMonitorHz(_monitorDevice);

        _capture = CreateCapture(_opt.CaptureMethod, hwnd);
        _window = new OutputWindow(_monitor);
        _presenter = new Presenter(_gpu, _window.Hwnd, _monitor.Width, _monitor.Height);
        _compositor = new Compositor(_gpu);
        _cursor = new CursorManager(_gpu, _opt.CursorCapture, _opt.DrawCursor, _opt.AdjustCursorSpeed);
        _cursor.SetExclusionRects(_exclusions);
        _window.RawMouseDelta += (dx, dy) => _cursor?.OnRawMouseDelta(dx, dy);

        ComputeLayout(_client.Width, _client.Height);
        // Pre-build the effect chain for the current client size (compiles only this algorithm's shaders).
        RebuildPipeline(_client.Width, _client.Height);

        _needRender = true;
        _statsClock.Restart();
        return Info();
    }

    private ICaptureSource CreateCapture(string method, IntPtr hwnd)
    {
        method = (method ?? "auto").ToLowerInvariant();
        if (method == "gdi") return new GdiCapture(_gpu, hwnd);
        try
        {
            return new WgcCapture(_gpu, hwnd);
        }
        catch (Exception ex) when (method == "auto")
        {
            _events.Log("warn", "WGC capture failed, falling back to GDI: " + ex.Message);
            return new GdiCapture(_gpu, hwnd);
        }
    }

    private SessionInfo Info() => new(_client.Width, _client.Height,
        _monitor.Left + _dst.Left, _monitor.Top + _dst.Top, _dst.Width, _dst.Height,
        _monitor.Left, _monitor.Top, _monitor.Width, _monitor.Height, _capture?.Method ?? "", _opt.Algorithm);

    private void ComputeLayout(int sw, int sh)
    {
        _box = Layout.ComputeBox(_monitor.Width, _monitor.Height, _opt.TargetWidth, _opt.TargetHeight);
        _dst = Layout.ComputeDest(sw, sh, _box, _opt.ScaleMode);
        UpdateCursorGeometry();
    }

    private void UpdateCursorGeometry()
    {
        if (_cursor == null) return;
        var dstScreen = RECT.FromXYWH(_monitor.Left + _dst.Left, _monitor.Top + _dst.Top, _dst.Width, _dst.Height);
        var vis = RECT.Intersect(RECT.Intersect(_dst, _box), new RECT(0, 0, _monitor.Width, _monitor.Height));
        var visScreen = RECT.FromXYWH(_monitor.Left + vis.Left, _monitor.Top + vis.Top, vis.Width, vis.Height);
        _cursor.UpdateGeometry(_client, dstScreen, visScreen, _monitor);
    }

    private void RebuildPipeline(int sw, int sh)
    {
        _pipeline?.Dispose();
        _pipeline = null;
        var passes = Algorithms.Build(_opt.Algorithm, sw, sh, _dst.Width, _dst.Height, _opt.Sharpness);
        _pipeline = new EffectPipeline(_gpu, passes, sw, sh);
        _needRender = true;
    }

    public SessionInfo ApplyUpdate(string? algorithm, float? sharpness, ScaleMode? mode, int? targetW, int? targetH)
    {
        if (algorithm != null) _opt.Algorithm = algorithm;
        if (sharpness != null) _opt.Sharpness = sharpness.Value;
        if (mode != null) _opt.ScaleMode = mode.Value;
        if (targetW != null) _opt.TargetWidth = Math.Max(0, targetW.Value);
        if (targetH != null) _opt.TargetHeight = Math.Max(0, targetH.Value);
        int sw = _capture?.Texture != null ? _capture.Width : _client.Width;
        int sh = _capture?.Texture != null ? _capture.Height : _client.Height;
        ComputeLayout(sw, sh);
        RebuildPipeline(sw, sh);
        return Info();
    }

    public void SetExclusionRects(List<RECT> rects)
    {
        _exclusions = rects;
        _cursor?.SetExclusionRects(rects);
    }

    // Returns a stop reason, or null to continue.
    public string? Tick()
    {
        var hwnd = _opt.Hwnd;
        if (!Win32.IsWindow(hwnd) || (_capture?.SourceClosed ?? false)) return "sourceClosed";

        // ---- focus / minimize handling ----
        bool minimized = Win32.IsIconic(hwnd);
        var fg = Win32.GetForegroundWindow();
        uint fgPid = fg != IntPtr.Zero ? Win32.GetWindowPid(fg) : 0;
        bool gameFg = fg == hwnd || (fgPid != 0 && fgPid == _gamePid);
        if (fg != _lastFg)
        {
            _lastFg = fg;
            _fgDesktopOtherMonitor = fg != IntPtr.Zero && Win32.IsDesktopWindow(fg) && Win32.GetCursorPos(out var curPt) && !_monitor.Contains(curPt.X, curPt.Y);
            _lastTopmostTick = 0; // trigger immediate topmost check if on another monitor
        }
        bool otherMonitorFg = fg != IntPtr.Zero && (_fgDesktopOtherMonitor || !Win32.IsWindowOnMonitor(fg, _monitor));
        bool friendlyFg = _opt.IgnoreFocus || fg == IntPtr.Zero || fgPid == OurPid || _opt.FriendlyPids.Contains(fgPid) || otherMonitorFg;

        if (_paused)
        {
            if (!minimized && (gameFg || _opt.IgnoreFocus)) Resume();
            else { _capture?.Poll(); return null; }
        }
        else if (minimized) { Pause("sourceMinimized"); return null; }
        else if (!gameFg && !friendlyFg) { Pause("focusLost"); return null; }

        // When focus is on another monitor (e.g. desktop / Discord), Windows can raise the primary taskbar above
        // our fullscreen topmost output window — keep output window topmost while the game isn't foreground.
        if (otherMonitorFg && !gameFg && _window is { Visible: true })
        {
            long now = Environment.TickCount64;
            if (now - _lastTopmostTick >= 350)
            {
                _lastTopmostTick = now;
                _window.EnsureTopmost();
            }
        }

        // ---- geometry ----
        if (Win32.TryGetClientScreenRect(hwnd, out var client) && !client.IsEmpty)
        {
            if (!client.Equals(_client))
            {
                _client = client;
                if (Win32.TryGetMonitor(hwnd, out var mon, out var dev) && !mon.Equals(_monitor))
                {
                    _monitor = mon; _monitorDevice = dev; _monitorHz = Win32.GetMonitorHz(dev);
                    _window!.Move(mon);
                    _presenter!.Resize(mon.Width, mon.Height);
                    _needCompose = true;
                }
                if (_client.Width >= _monitor.Width && _client.Height >= _monitor.Height) return "sourceTooLarge";
                UpdateCursorGeometry();
            }
        }

        // ---- capture ----
        bool newFrame = _capture!.Poll();
        if (newFrame)
        {
            _captureFrames++;
            _hasFrame = true;
            if (_pipeline == null || _pipeline.InputWidth != _capture.Width || _pipeline.InputHeight != _capture.Height)
            {
                ComputeLayout(_capture.Width, _capture.Height);
                RebuildPipeline(_capture.Width, _capture.Height);
            }
            _needRender = true;
        }

        // ---- cursor ----
        CursorManager.Snapshot cur = default;
        if (_cursor != null)
        {
            cur = _cursor.Update();
            if (cur != _lastCursor) { _lastCursor = cur; _needCompose = true; }
        }

        if (!_hasFrame || _pipeline == null) return null;
        if (_needRender || _needCompose)
        {
            long t0 = Stopwatch.GetTimestamp();
            if (_needRender) _pipeline.Execute(_capture.Srv!);
            var draw = _cursor?.GetDraw(cur, _monitor.Left, _monitor.Top);
            _compositor!.Compose(_presenter!.BackBuffer, _presenter.Rtv, _presenter.Width, _presenter.Height, _box, _dst, _pipeline.OutputTexture, draw);
            _frameTimeAccum += Stopwatch.GetElapsedTime(t0).TotalMilliseconds;
            _frameTimeCount++;
            _presenter.Present(_opt.VSync);
            _presents++;
            _needRender = _needCompose = false;
            if (!_window!.Visible)
            {
                _window.Show();
                _cursor?.Engage();
            }
        }
        return null;
    }

    public void MaybeSendStats()
    {
        double el = _statsClock.Elapsed.TotalSeconds;
        if (el < 1.0) return;
        double ft = _frameTimeCount > 0 ? _frameTimeAccum / _frameTimeCount : 0;
        _events.Stats(Math.Round(_captureFrames / el, 1), Math.Round(_presents / el, 1), _monitorHz, Math.Round(ft, 3));
        _captureFrames = 0; _presents = 0; _frameTimeAccum = 0; _frameTimeCount = 0;
        _statsClock.Restart();
    }

    private void Pause(string reason)
    {
        _paused = true;
        _pauseReason = reason;
        _window?.Hide();
        _cursor?.ReleaseAll();
        if (_capture != null) _capture.Paused = true;
        _events.Paused(reason);
    }

    private void Resume()
    {
        _paused = false;
        if (_capture != null) _capture.Paused = false;
        _needRender = true; // window is shown (and cursor engaged) after the next present
        _events.Resumed();
    }

    public string Screenshot(string path)
    {
        if (_pipeline == null || !_hasFrame) throw new InvalidOperationException("No frame has been rendered yet");
        if (_needRender && _capture?.Srv != null) { _pipeline.Execute(_capture.Srv); _needRender = false; }
        var data = _gpu.ReadBackBgra(_pipeline.OutputTexture, out int w, out int h);
        ImageIO.SaveBgraPng(path, data, w, h);
        return path;
    }

    public void Dispose()
    {
        try { _cursor?.Dispose(); } catch { }
        CursorManager.EmergencyRestore();
        try { _window?.Hide(); } catch { }
        try { _pipeline?.Dispose(); } catch { }
        try { _compositor?.Dispose(); } catch { }
        try { _presenter?.Dispose(); } catch { }
        try { _window?.Dispose(); } catch { }
        try { _capture?.Dispose(); } catch { }
        try { _gpu.Context.ClearState(); _gpu.Context.Flush(); } catch { }
    }
}

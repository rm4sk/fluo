using Fluo.Upscaler.Graphics;
using Fluo.Upscaler.Native;
using Fluo.Upscaler.Rendering;
using Vortice.Direct3D11;
using Vortice.DXGI;

namespace Fluo.Upscaler.Cursor;

// Cursor capture while scaling:
//  * the real cursor is clipped (ClipCursor) to the game's client rect and the system cursor is hidden
//    (Magnification API MagShowSystemCursor), the cursor shape is drawn into the scaled image at the mapped point;
//  * exclusion rects (launcher overlay, screen coordinates) temporarily release the cursor;
//  * optional mouse-speed reduction, original value persisted in %TEMP%\fluo_mouse_speed.restore until restored.
// All global side effects are tracked in static fields so EmergencyRestore() can undo them from any exit path.
internal sealed class CursorManager : IDisposable
{
    private enum State { Released, Captured, Excluded }

    private readonly GpuDevice? _gpu;
    private readonly bool _captureEnabled, _drawEnabled, _adjustSpeed;
    private State _state = State.Released;
    private List<RECT> _exclusions = new();
    private RECT _src;          // game client rect, screen coords
    private RECT _dst;          // scaled image rect, screen coords
    private RECT _visible;      // visible part of _dst (inside box/monitor), screen coords
    private RECT _monitor;      // output monitor rect, screen coords
    private List<RECT> _otherMonitors = new();
    private int _pushLeft, _pushRight, _pushTop, _pushBottom;
    private const int EscapeThreshold = 2;
    private double _sx = 1, _sy = 1;
    private bool _magInit;

    private sealed class CachedCursor : IDisposable
    {
        public required CursorImage Image;
        public required ID3D11Texture2D ColorTex; public required ID3D11ShaderResourceView ColorSrv;
        public ID3D11Texture2D? InvTex; public ID3D11ShaderResourceView? InvSrv;
        public long LastUse;
        public void Dispose() { ColorSrv.Dispose(); ColorTex.Dispose(); InvSrv?.Dispose(); InvTex?.Dispose(); }
    }
    private readonly Dictionary<IntPtr, CachedCursor?> _cache = new();
    private long _useCounter;

    // ---- global state for crash-safe restore ----
    private static readonly object s_lock = new();
    private static bool s_hidden, s_clipped;
    private static int s_origSpeed = -1;
    public static string SpeedRestoreFile => Path.Combine(Path.GetTempPath(), "fluo_mouse_speed.restore");

    public CursorManager(GpuDevice? gpu, bool captureEnabled, bool drawEnabled, bool adjustSpeed)
    {
        _gpu = gpu;
        _captureEnabled = captureEnabled;
        _drawEnabled = drawEnabled && captureEnabled; // see UPSCALER_IPC.md: drawing only makes sense with capture
        _adjustSpeed = adjustSpeed && captureEnabled;
    }

    public bool CaptureEnabled => _captureEnabled;
    public bool IsCaptured => _state == State.Captured;
    public bool NeedsPolling => _captureEnabled;

    public void SetExclusionRects(List<RECT> rects) => _exclusions = rects;

    public void UpdateGeometry(RECT srcClientScreen, RECT dstScreen, RECT visibleScreen, RECT monitorScreen)
    {
        bool srcChanged = !_src.Equals(srcClientScreen);
        bool monChanged = !_monitor.Equals(monitorScreen);
        _src = srcClientScreen; _dst = dstScreen; _visible = visibleScreen; _monitor = monitorScreen;
        _sx = _src.Width > 0 ? (double)_dst.Width / _src.Width : 1;
        _sy = _src.Height > 0 ? (double)_dst.Height / _src.Height : 1;
        if (monChanged || _otherMonitors.Count == 0) RefreshOtherMonitors();
        if (_state == State.Captured)
        {
            if (srcChanged) Clip();
            if (_adjustSpeed) ApplySpeed();
        }
    }

    private void RefreshOtherMonitors()
    {
        _otherMonitors = Win32.GetAllMonitors().Where(m => !m.Equals(_monitor)).ToList();
    }

    private void ResetEdgePush() => _pushLeft = _pushRight = _pushTop = _pushBottom = 0;

    // Start / resume capturing (called when scaling becomes visible).
    public void Engage()
    {
        if (!_captureEnabled || _src.IsEmpty) return;
        RefreshOtherMonitors();
        ResetEdgePush();
        Win32.GetCursorPos(out var p);
        if (InExclusion(p.X, p.Y) || !_monitor.Contains(p.X, p.Y)) { _state = State.Excluded; return; }
        Capture(null);
    }

    // Stop / pause: give the cursor back to the user.
    public void ReleaseAll()
    {
        if (_state == State.Captured) { /* cursor stays at its real (source) position */ }
        _state = State.Released;
        ResetEdgePush();
        RestoreGlobal();
    }

    private void Capture(POINT? moveTo)
    {
        ResetEdgePush();
        Clip();
        if (moveTo is { } m) Win32.SetCursorPos(m.X, m.Y);
        HideSystemCursor();
        if (_adjustSpeed) ApplySpeed();
        _state = State.Captured;
    }

    // Called from WM_INPUT raw mouse events so pushing past a clipped edge smoothly moves onto an adjacent monitor.
    public void OnRawMouseDelta(int dx, int dy)
    {
        if (!_captureEnabled || _state != State.Captured || _otherMonitors.Count == 0) return;
        if (Win32.IsAnyMouseButtonDown()) { ResetEdgePush(); return; }
        if (!Win32.GetCursorPos(out var p)) return;

        if (p.X <= _src.Left && dx < 0) _pushLeft += -dx; else _pushLeft = 0;
        if (p.X >= _src.Right - 1 && dx > 0) _pushRight += dx; else _pushRight = 0;
        if (p.Y <= _src.Top && dy < 0) _pushTop += -dy; else _pushTop = 0;
        if (p.Y >= _src.Bottom - 1 && dy > 0) _pushBottom += dy; else _pushBottom = 0;

        var m = Map(p);
        if (_pushLeft >= EscapeThreshold && TryEscape(-1, 0, m)) return;
        if (_pushRight >= EscapeThreshold && TryEscape(1, 0, m)) return;
        if (_pushTop >= EscapeThreshold && TryEscape(0, -1, m)) return;
        if (_pushBottom >= EscapeThreshold && TryEscape(0, 1, m)) return;
    }

    private bool TryEscape(int dirX, int dirY, POINT mapped)
    {
        RECT? target = FindNeighborMonitor(dirX, dirY, mapped);
        if (target is not { } om) return false;

        int tx, ty;
        if (dirX < 0)
        {
            tx = Math.Max(om.Left, om.Right - 4);
            ty = Math.Clamp(mapped.Y, om.Top + 2, Math.Max(om.Top + 2, om.Bottom - 3));
        }
        else if (dirX > 0)
        {
            tx = Math.Min(om.Right - 1, om.Left + 4);
            ty = Math.Clamp(mapped.Y, om.Top + 2, Math.Max(om.Top + 2, om.Bottom - 3));
        }
        else if (dirY < 0)
        {
            tx = Math.Clamp(mapped.X, om.Left + 2, Math.Max(om.Left + 2, om.Right - 3));
            ty = Math.Max(om.Top, om.Bottom - 4);
        }
        else
        {
            tx = Math.Clamp(mapped.X, om.Left + 2, Math.Max(om.Left + 2, om.Right - 3));
            ty = Math.Min(om.Bottom - 1, om.Top + 4);
        }

        ResetEdgePush();
        RestoreGlobal();
        Win32.SetCursorPos(tx, ty);
        _state = State.Excluded;
        return true;
    }

    private RECT? FindNeighborMonitor(int dirX, int dirY, POINT mapped)
    {
        RECT? exact = null;
        RECT? fallback = null;
        int bestDist = int.MaxValue;
        foreach (var om in _otherMonitors)
        {
            bool onSide;
            bool aligns;
            int dist;
            if (dirX < 0)
            {
                onSide = om.Right <= _monitor.Left + 2 && om.Bottom > _monitor.Top && om.Top < _monitor.Bottom;
                aligns = mapped.Y >= om.Top && mapped.Y < om.Bottom;
                dist = Math.Abs(_monitor.Left - om.Right);
            }
            else if (dirX > 0)
            {
                onSide = om.Left >= _monitor.Right - 2 && om.Bottom > _monitor.Top && om.Top < _monitor.Bottom;
                aligns = mapped.Y >= om.Top && mapped.Y < om.Bottom;
                dist = Math.Abs(om.Left - _monitor.Right);
            }
            else if (dirY < 0)
            {
                onSide = om.Bottom <= _monitor.Top + 2 && om.Right > _monitor.Left && om.Left < _monitor.Right;
                aligns = mapped.X >= om.Left && mapped.X < om.Right;
                dist = Math.Abs(_monitor.Top - om.Bottom);
            }
            else
            {
                onSide = om.Top >= _monitor.Bottom - 2 && om.Right > _monitor.Left && om.Left < _monitor.Right;
                aligns = mapped.X >= om.Left && mapped.X < om.Right;
                dist = Math.Abs(om.Top - _monitor.Bottom);
            }
            if (!onSide || dist > 4) continue;
            if (aligns) { exact = om; break; }
            if (dist < bestDist) { bestDist = dist; fallback = om; }
        }
        return exact ?? fallback;
    }

    private void Clip()
    {
        var r = _src;
        if (r.IsEmpty) return;
        lock (s_lock) { s_clipped = true; }
        Win32.ClipCursor(ref r);
    }

    private void HideSystemCursor()
    {
        try
        {
            if (!_magInit) _magInit = Win32.MagInitialize();
            if (_magInit && Win32.MagShowSystemCursor(false)) lock (s_lock) { s_hidden = true; }
        }
        catch (Exception ex) { Log.Warn("Cannot hide system cursor: " + ex.Message); _magInit = false; }
    }

    private bool InExclusion(int x, int y)
    {
        foreach (var r in _exclusions) if (r.Contains(x, y)) return true;
        return false;
    }

    private POINT Map(POINT p) => new(
        (int)Math.Round(_dst.Left + (p.X - _src.Left + 0.5) * _sx - 0.5),
        (int)Math.Round(_dst.Top + (p.Y - _src.Top + 0.5) * _sy - 0.5));

    private POINT Unmap(POINT q) => new(
        Math.Clamp((int)Math.Floor(_src.Left + (q.X - _dst.Left + 0.5) / _sx), _src.Left, _src.Right - 1),
        Math.Clamp((int)Math.Floor(_src.Top + (q.Y - _dst.Top + 0.5) / _sy), _src.Top, _src.Bottom - 1));

    public readonly record struct Snapshot(bool Visible, IntPtr Shape, int X, int Y);

    // Per-tick update. Returns the cursor draw state (screen coords of the mapped hot spot).
    public Snapshot Update()
    {
        if (!_captureEnabled || _state == State.Released) return default;
        var ci = new CURSORINFO { cbSize = (uint)System.Runtime.InteropServices.Marshal.SizeOf<CURSORINFO>() };
        if (!Win32.GetCursorInfo(ref ci)) Win32.GetCursorPos(out ci.ptScreenPos);
        var p = ci.ptScreenPos;

        if (_state == State.Captured)
        {
            var m = Map(p);
            if (InExclusion(m.X, m.Y))
            {
                // Hand the cursor to the overlay at the same visual point.
                RestoreGlobal();
                Win32.SetCursorPos(m.X, m.Y);
                _state = State.Excluded;
                return default;
            }
            // Re-assert the clip if something (the game, Windows on focus change) reset it.
            if (Win32.GetClipCursor(out var cur) && !cur.Equals(_src)) Clip();
            bool showing = (ci.flags & Win32.CURSOR_SHOWING) != 0 && ci.hCursor != IntPtr.Zero;
            return new Snapshot(_drawEnabled && showing, ci.hCursor, m.X, m.Y);
        }
        else // Excluded
        {
            if (!Win32.IsAnyMouseButtonDown() && !InExclusion(p.X, p.Y) && _visible.Contains(p.X, p.Y))
            {
                Capture(Unmap(p));
                return Update();
            }
            return default;
        }
    }

    // Draw parameters in surface coordinates (surface origin = monitor top-left in screen coords).
    public CursorDraw? GetDraw(Snapshot s, int originX, int originY)
    {
        if (!s.Visible || _gpu == null) return null;
        var cc = GetCached(s.Shape);
        if (cc == null) return null;
        double scale = (_sx + _sy) / 2;
        float w = (float)(cc.Image.Width * scale), h = (float)(cc.Image.Height * scale);
        float x = (float)(s.X - originX - cc.Image.HotX * scale);
        float y = (float)(s.Y - originY - cc.Image.HotY * scale);
        return new CursorDraw(cc.ColorSrv, cc.InvSrv, x, y, w, h);
    }

    private CachedCursor? GetCached(IntPtr h)
    {
        _useCounter++;
        if (_cache.TryGetValue(h, out var c)) { if (c != null) c.LastUse = _useCounter; return c; }
        if (_cache.Count >= 48)
        {
            var oldest = _cache.Where(kv => kv.Value != null).OrderBy(kv => kv.Value!.LastUse).FirstOrDefault();
            if (oldest.Value != null) { oldest.Value.Dispose(); _cache.Remove(oldest.Key); }
            else _cache.Clear();
        }
        CachedCursor? created = null;
        try
        {
            var img = CursorImage.FromHandle(h);
            if (img != null)
            {
                var (ct, cs) = MakeTex(img.Color, img.Width, img.Height);
                ID3D11Texture2D? it = null; ID3D11ShaderResourceView? isrv = null;
                if (img.Invert != null) (it, isrv) = MakeTex(img.Invert, img.Width, img.Height);
                created = new CachedCursor { Image = img, ColorTex = ct, ColorSrv = cs, InvTex = it, InvSrv = isrv, LastUse = _useCounter };
            }
        }
        catch (Exception ex) { Log.Warn("Cursor conversion failed: " + ex.Message); }
        _cache[h] = created;
        return created;
    }

    private (ID3D11Texture2D, ID3D11ShaderResourceView) MakeTex(byte[] data, int w, int h)
    {
        var tex = _gpu!.CreateTexture(w, h, Format.B8G8R8A8_UNorm, renderTarget: false);
        unsafe
        {
            fixed (byte* p = data) _gpu.Context.UpdateSubresource(tex, 0, null, (IntPtr)p, (uint)(w * 4), (uint)(w * h * 4));
        }
        return (tex, _gpu.Device.CreateShaderResourceView(tex, null));
    }

    // ---- mouse speed ----
    private static readonly double[] SpeedMul = { 0, 1 / 32.0, 1 / 16.0, 1 / 8.0, 2 / 8.0, 3 / 8.0, 4 / 8.0, 5 / 8.0, 6 / 8.0, 7 / 8.0, 1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 2.75, 3.0, 3.25, 3.5 };

    private void ApplySpeed()
    {
        try
        {
            lock (s_lock)
            {
                if (s_origSpeed < 0)
                {
                    if (!Win32.SystemParametersInfoW(Win32.SPI_GETMOUSESPEED, 0, out int cur, 0) || cur < 1 || cur > 20) return;
                    File.WriteAllText(SpeedRestoreFile, cur.ToString()); // crash-safe record BEFORE changing
                    s_origSpeed = cur;
                }
                double scale = Math.Max(1.0, (_sx + _sy) / 2);
                double target = SpeedMul[s_origSpeed] / scale;
                int best = 1; double bestErr = double.MaxValue;
                for (int i = 1; i <= 20; i++)
                {
                    double err = Math.Abs(Math.Log(SpeedMul[i] / target));
                    if (err < bestErr) { bestErr = err; best = i; }
                }
                Win32.SystemParametersInfoW(Win32.SPI_SETMOUSESPEED, 0, (IntPtr)best, 0);
            }
        }
        catch (Exception ex) { Log.Warn("Mouse speed adjust failed: " + ex.Message); }
    }

    // Restores a speed value left over by a crashed instance.
    public static void RestoreStaleSpeedFile()
    {
        try
        {
            var f = SpeedRestoreFile;
            if (!File.Exists(f)) return;
            if (int.TryParse(File.ReadAllText(f).Trim(), out int v) && v >= 1 && v <= 20)
                Win32.SystemParametersInfoW(Win32.SPI_SETMOUSESPEED, 0, (IntPtr)v, Win32.SPIF_SENDCHANGE);
            File.Delete(f);
        }
        catch { }
    }

    private static void RestoreGlobal()
    {
        lock (s_lock)
        {
            if (s_clipped) { try { Win32.ClipCursorNull(IntPtr.Zero); } catch { } s_clipped = false; }
            if (s_hidden) { try { Win32.MagShowSystemCursor(true); } catch { } s_hidden = false; }
            if (s_origSpeed >= 0)
            {
                try
                {
                    Win32.SystemParametersInfoW(Win32.SPI_SETMOUSESPEED, 0, (IntPtr)s_origSpeed, 0);
                    File.Delete(SpeedRestoreFile);
                }
                catch { }
                s_origSpeed = -1;
            }
        }
    }

    // Safe to call from any thread / exit path, any number of times.
    public static void EmergencyRestore()
    {
        try { RestoreGlobal(); } catch { }
    }

    public void Dispose()
    {
        ReleaseAll();
        foreach (var c in _cache.Values) c?.Dispose();
        _cache.Clear();
        if (_magInit) { try { Win32.MagUninitialize(); } catch { } _magInit = false; }
    }
}

using Fluo.Upscaler.Graphics;
using Fluo.Upscaler.Native;
using Vortice.Direct3D11;
using Vortice.Mathematics;
using Windows.Graphics;
using Windows.Graphics.Capture;
using Windows.Graphics.DirectX;
using Windows.Graphics.DirectX.Direct3D11;

namespace Fluo.Upscaler.Capture;

// Windows.Graphics.Capture of a single window. Frames are cropped to the client area.
internal sealed class WgcCapture : ICaptureSource
{
    private readonly GpuDevice _gpu;
    private readonly IntPtr _hwnd;
    private readonly GraphicsCaptureItem _item;
    private readonly IDirect3DDevice _winrtDevice;
    private Direct3D11CaptureFramePool _pool;
    private readonly GraphicsCaptureSession _session;
    private readonly AutoResetEvent _frameEvent = new(false);
    private SourceTexture _src;        // current image
    private SourceTexture _cand;       // newly arrived frame, promoted to _src only if it differs
    private readonly FrameDiff _diff;
    private SizeInt32 _poolSize;
    private volatile bool _closed;
    private bool _disposed;

    public string Method => "wgc";
    public IntPtr FrameEventHandle => _frameEvent.SafeWaitHandle.DangerousGetHandle();
    public ID3D11Texture2D? Texture => _src.Texture;
    public ID3D11ShaderResourceView? Srv => _src.Srv;
    public int Width => _src.Width;
    public int Height => _src.Height;
    public bool SourceClosed => _closed;
    public bool Paused { get; set; }
    public bool BorderDisabled { get; }
    public bool DetectDuplicates { get; set; } = true;

    public WgcCapture(GpuDevice gpu, IntPtr hwnd)
    {
        _gpu = gpu;
        _hwnd = hwnd;
        _src = new SourceTexture(gpu);
        _cand = new SourceTexture(gpu);
        _diff = new FrameDiff(gpu);
        if (!GraphicsCaptureSession.IsSupported()) throw new NotSupportedException("Windows.Graphics.Capture is not supported");
        _item = WinRtInterop.CreateItemForWindow(hwnd);
        _item.Closed += (_, _) => { _closed = true; _frameEvent.Set(); };
        _winrtDevice = WinRtInterop.CreateWinRtDevice(gpu.Device);
        _poolSize = _item.Size;
        if (_poolSize.Width <= 0 || _poolSize.Height <= 0) _poolSize = new SizeInt32 { Width = 1, Height = 1 };
        _pool = Direct3D11CaptureFramePool.CreateFreeThreaded(_winrtDevice, DirectXPixelFormat.B8G8R8A8UIntNormalized, 2, _poolSize);
        _pool.FrameArrived += OnFrameArrived;
        _session = _pool.CreateCaptureSession(_item);
        try { _session.IsCursorCaptureEnabled = false; } catch { /* older builds */ }
        BorderDisabled = WinRtInterop.TryDisableBorder(_session); // Windows 11 only; Win10 shows a yellow border
        _session.StartCapture();
    }

    private void OnFrameArrived(Direct3D11CaptureFramePool sender, object args)
    {
        try { _frameEvent.Set(); } catch { }
    }

    public bool Poll()
    {
        if (_disposed) return false;
        Direct3D11CaptureFrame? last = null;
        while (true)
        {
            var f = _pool.TryGetNextFrame();
            if (f == null) break;
            last?.Dispose();
            last = f;
        }
        if (last == null) return false;
        bool changed = false;
        using (last)
        {
            var cs = last.ContentSize;
            bool resized = cs.Width != _poolSize.Width || cs.Height != _poolSize.Height;
            using (var tex = WinRtInterop.GetTexture(last.Surface))
            {
                var td = tex.Description;
                int contentW = Math.Min(cs.Width, (int)td.Width), contentH = Math.Min(cs.Height, (int)td.Height);
                if (!Win32.TryGetClientScreenRect(_hwnd, out var client) || client.IsEmpty)
                {
                    if (resized) RecreatePool(cs);
                    return false;
                }
                var frame = Win32.GetExtendedFrameBounds(_hwnd);
                int ox = Math.Max(0, client.Left - frame.Left), oy = Math.Max(0, client.Top - frame.Top);
                // When the window is DPI-virtualized or mid-resize the frame may not match; clamp to the content.
                int cw = Math.Min(client.Width, contentW - ox), ch = Math.Min(client.Height, contentH - oy);
                if (cw <= 0 || ch <= 0) { ox = 0; oy = 0; cw = contentW; ch = contentH; }
                if (cw > 0 && ch > 0)
                {
                    _cand.Ensure(cw, ch);
                    _gpu.Context.CopySubresourceRegion(_cand.Texture!, 0, 0, 0, 0, tex, 0, new Box(ox, oy, 0, ox + cw, oy + ch, 1));
                    bool sameSize = _src.Texture != null && _src.Width == cw && _src.Height == ch;
                    if (!sameSize || !DetectDuplicates || _diff.Differs(_cand.Srv!, _src.Srv!, cw, ch))
                    {
                        (_src, _cand) = (_cand, _src);
                        changed = true;
                    }
                }
            }
            if (resized) RecreatePool(cs);
        }
        return changed;
    }

    private void RecreatePool(SizeInt32 size)
    {
        if (size.Width <= 0 || size.Height <= 0) return;
        _poolSize = size;
        _pool.Recreate(_winrtDevice, DirectXPixelFormat.B8G8R8A8UIntNormalized, 2, size);
    }

    // Waits for the first frame (used by --capture-test).
    public bool WaitFirstFrame(int timeoutMs)
    {
        var sw = System.Diagnostics.Stopwatch.StartNew();
        while (sw.ElapsedMilliseconds < timeoutMs)
        {
            if (Poll()) return true;
            _frameEvent.WaitOne(50);
        }
        return false;
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        try { _pool.FrameArrived -= OnFrameArrived; } catch { }
        try { _session.Dispose(); } catch { }
        try { _pool.Dispose(); } catch { }
        try { (_winrtDevice as IDisposable)?.Dispose(); } catch { }
        _src.Dispose();
        _cand.Dispose();
        _diff.Dispose();
        _frameEvent.Dispose();
    }
}

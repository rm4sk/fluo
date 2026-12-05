using System.Diagnostics;
using Fluo.Upscaler.Capture;
using Fluo.Upscaler.Effects;
using Fluo.Upscaler.Graphics;
using Fluo.Upscaler.Native;
using Fluo.Upscaler.Rendering;
using Fluo.Upscaler.Session;
using Vortice.Direct3D11;
using Vortice.DXGI;

namespace Fluo.Upscaler;

// --image, --capture-test and --demo command-line modes.
internal static class OfflineModes
{
    public static int RunImage(Args a)
    {
        string input = a.Get("--image") ?? throw new ArgumentException("--image <file> required");
        string output = a.Get("--out") ?? throw new ArgumentException("--out <file> required");
        string alg = a.Get("--algorithm", "fsr")!;
        int W = a.GetInt("--width", 0), H = a.GetInt("--height", 0);
        if (W <= 0 || H <= 0) throw new ArgumentException("--width/--height required");
        if (!Algorithms.IsKnown(alg)) throw new ArgumentException("Unknown algorithm " + alg);
        float sharp = a.GetFloat("--sharpness", 0.3f);
        var mode = Layout.ParseMode(a.Get("--scale-mode", "fit"));

        var pixels = ImageIO.LoadBgra(input, out int sw, out int sh);
        using var gpu = new GpuDevice();
        using var srcTex = UploadBgra(gpu, pixels, sw, sh);
        using var srcSrv = gpu.Device.CreateShaderResourceView(srcTex, null);
        var sw0 = Stopwatch.StartNew();
        var result = ScaleToCanvas(gpu, srcSrv, sw, sh, alg, sharp, mode, W, H);
        ImageIO.SaveBgraPng(output, result, W, H);
        Log.Info($"{alg}: {sw}x{sh} -> {W}x{H} ({Layout.ModeName(mode)}) in {sw0.ElapsedMilliseconds} ms -> {output}");
        return 0;
    }

    public static ID3D11Texture2D UploadBgra(GpuDevice gpu, byte[] pixels, int w, int h)
    {
        var tex = gpu.CreateTexture(w, h, Format.B8G8R8A8_UNorm, renderTarget: false);
        unsafe
        {
            fixed (byte* p = pixels) gpu.Context.UpdateSubresource(tex, 0, null, (IntPtr)p, (uint)(w * 4), (uint)(w * h * 4));
        }
        return tex;
    }

    // Runs the effect chain and composes the result onto a black W x H canvas (same code path as on screen).
    public static byte[] ScaleToCanvas(GpuDevice gpu, ID3D11ShaderResourceView src, int sw, int sh, string alg, float sharp, ScaleMode mode, int W, int H)
    {
        var box = Layout.ComputeBox(W, H, 0, 0);
        var dst = Layout.ComputeDest(sw, sh, box, mode);
        using var pipeline = new EffectPipeline(gpu, Algorithms.Build(alg, sw, sh, dst.Width, dst.Height, sharp), sw, sh);
        pipeline.Execute(src);
        using var canvas = gpu.CreateTexture(W, H, Format.B8G8R8A8_UNorm);
        using var rtv = gpu.Device.CreateRenderTargetView(canvas, null);
        using var comp = new Compositor(gpu);
        comp.Compose(canvas, rtv, W, H, box, dst, pipeline.OutputTexture, null);
        return gpu.ReadBackBgra(canvas, out _, out _);
    }

    public static int RunCaptureTest(Args a)
    {
        var hwnd = new IntPtr(a.GetLong("--hwnd", 0));
        string output = a.Get("--out") ?? throw new ArgumentException("--out <file> required");
        string method = a.Get("--capture", "wgc")!.ToLowerInvariant();
        if (!Win32.IsWindow(hwnd)) throw new ArgumentException("Invalid --hwnd");

        using var gpu = new GpuDevice();
        ICaptureSource cap;
        if (method == "gdi")
        {
            var g = new GdiCapture(gpu, hwnd, startThread: false);
            g.GrabOnce();
            g.Poll();
            cap = g;
        }
        else
        {
            var w = new WgcCapture(gpu, hwnd);
            if (!w.WaitFirstFrame(3000)) { w.Dispose(); throw new TimeoutException("No WGC frame within 3 s"); }
            Log.Info("WGC border disabled: " + w.BorderDisabled);
            int countMs = a.GetInt("--count-frames", 0); // diagnostics: how many frames WGC delivers on its own
            if (countMs > 0)
            {
                int n = 0; var t = Stopwatch.StartNew();
                while (t.ElapsedMilliseconds < countMs) { if (w.Poll()) n++; Thread.Sleep(2); }
                Log.Info($"WGC delivered {n} new frames in {countMs} ms");
            }
            cap = w;
        }
        using (cap)
        {
            if (cap.Texture == null || cap.Srv == null) throw new InvalidOperationException("Capture produced no image");
            Log.Info($"Captured {cap.Width}x{cap.Height} via {cap.Method}");
            string? alg = a.Get("--algorithm");
            int W = a.GetInt("--width", 0), H = a.GetInt("--height", 0);
            byte[] data; int ow, oh;
            if (alg != null && W > 0 && H > 0)
            {
                data = ScaleToCanvas(gpu, cap.Srv, cap.Width, cap.Height, alg, a.GetFloat("--sharpness", 0.3f), Layout.ParseMode(a.Get("--scale-mode", "fit")), W, H);
                ow = W; oh = H;
            }
            else data = gpu.ReadBackBgra(cap.Texture, out ow, out oh);
            ImageIO.SaveBgraPng(output, data, ow, oh);
            Log.Info("Saved " + output);
        }
        return 0;
    }

    // Diagnostics (not part of the contract): renders standard system cursors through the cursor
    // conversion + overlay shaders onto a gradient canvas, scaled 2x. No global side effects.
    public static int RunCursorTest(Args a)
    {
        string output = a.Get("--out") ?? throw new ArgumentException("--out <file> required");
        int[] ids = { 32512 /*ARROW*/, 32513 /*IBEAM*/, 32514 /*WAIT*/, 32649 /*HAND*/, 32646 /*SIZEALL*/, 32515 /*CROSS*/ };
        const int W = 640, H = 160;
        var bg = new byte[W * H * 4];
        for (int y = 0; y < H; y++)
            for (int x = 0; x < W; x++)
            {
                int o = (y * W + x) * 4;
                byte v = (byte)(x * 255 / (W - 1));
                bg[o] = v; bg[o + 1] = (byte)(y < H / 2 ? v : 255 - v); bg[o + 2] = (byte)(255 - v); bg[o + 3] = 255;
            }
        using var gpu = new GpuDevice();
        using var img = UploadBgra(gpu, bg, W, H);
        using var canvas = gpu.CreateTexture(W, H, Format.B8G8R8A8_UNorm);
        using var rtv = gpu.Device.CreateRenderTargetView(canvas, null);
        using var comp = new Compositor(gpu);
        var full = new RECT(0, 0, W, H);
        comp.Compose(canvas, rtv, W, H, full, full, img, null);
        var disposables = new List<IDisposable>();
        try
        {
            for (int i = 0; i < ids.Length; i++)
            {
                var hc = Win32.LoadCursorW(IntPtr.Zero, new IntPtr(ids[i]));
                var ci = Cursor.CursorImage.FromHandle(hc);
                if (ci == null) { Log.Warn($"cursor {ids[i]}: conversion failed"); continue; }
                Log.Info($"cursor {ids[i]}: {ci.Width}x{ci.Height} hot=({ci.HotX},{ci.HotY}) invert={(ci.Invert != null)}");
                var ct = UploadBgra(gpu, ci.Color, ci.Width, ci.Height); disposables.Add(ct);
                var cs = gpu.Device.CreateShaderResourceView(ct, null); disposables.Add(cs);
                ID3D11ShaderResourceView? isrv = null;
                if (ci.Invert != null)
                {
                    var it = UploadBgra(gpu, ci.Invert, ci.Width, ci.Height); disposables.Add(it);
                    isrv = gpu.Device.CreateShaderResourceView(it, null); disposables.Add(isrv);
                }
                comp.DrawCursorOnly(rtv, new CursorDraw(cs, isrv, 20 + i * 100, 40, ci.Width * 2f, ci.Height * 2f));
            }
            var data = gpu.ReadBackBgra(canvas, out _, out _);
            ImageIO.SaveBgraPng(output, data, W, H);
        }
        finally { foreach (var d in disposables) d.Dispose(); }
        return 0;
    }

    private sealed class ConsoleEvents : ISessionEvents
    {
        public void Started(SessionInfo i) => Fluo.Upscaler.Log.Info($"started: {i}");
        public void Stats(double c, double p, double hz, double ft) => Fluo.Upscaler.Log.Info($"stats: capture {c} fps, present {p} fps, monitor {hz} Hz, frame {ft} ms");
        public void Paused(string reason) => Fluo.Upscaler.Log.Info("paused: " + reason);
        public void Resumed() => Fluo.Upscaler.Log.Info("resumed");
        public void Error(string message, bool fatal) => Fluo.Upscaler.Log.Error(message);
        public void Log(string level, string message) => Fluo.Upscaler.Log.Info($"[{level}] {message}");
    }

    // Real on-screen scaling for at most 10 seconds, without cursor capture.
    public static int RunDemo(Args a)
    {
        var hwnd = new IntPtr(a.GetLong("--hwnd", 0));
        double seconds = Math.Clamp(a.GetFloat("--seconds", 3), 0.5f, 10f);
        var opt = new SessionOptions
        {
            Hwnd = hwnd,
            Algorithm = a.Get("--algorithm", "fsr")!,
            Sharpness = a.GetFloat("--sharpness", 0.3f),
            ScaleMode = Layout.ParseMode(a.Get("--scale-mode", "fit")),
            CaptureMethod = a.Get("--capture", "auto")!,
            CursorCapture = false, DrawCursor = false, AdjustCursorSpeed = false, IgnoreFocus = true,
        };
        using var gpu = new GpuDevice();
        var events = new ConsoleEvents();
        using var session = new ScalingSession(gpu, opt, events);
        try { events.Started(session.Start()); }
        catch (SessionStopException ex) { Log.Error($"stopped: {ex.Reason} ({ex.Message})"); return 3; }
        using var timer = new HighResTimer();
        var clock = Stopwatch.StartNew();
        while (clock.Elapsed.TotalSeconds < seconds)
        {
            MessagePump.Wait(timer, session.WaitMs, session.FrameEventHandle);
            var reason = session.Tick();
            if (reason != null) { Log.Info("stopped: " + reason); break; }
            session.MaybeSendStats();
        }
        return 0;
    }
}

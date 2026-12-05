using System.Diagnostics;
using System.Text.Json;
using Fluo.Upscaler.Cursor;
using Fluo.Upscaler.Effects;
using Fluo.Upscaler.Graphics;
using Fluo.Upscaler.Native;
using Fluo.Upscaler.Rendering;
using Fluo.Upscaler.Session;

namespace Fluo.Upscaler.Ipc;

// --ipc mode: JSON commands on stdin, JSON events on stdout (see docs/UPSCALER_IPC.md).
// The main thread owns the output window, the D3D device and the session; stdin is read on a background thread.
internal sealed class IpcHost : IDisposable, ISessionEvents
{
    private readonly int _parentPid;
    private readonly EventWriter _out = new();
    private readonly StdinReader _in = new();
    private readonly HighResTimer _timer = new();
    private GpuDevice? _gpu;
    private ScalingSession? _session;
    private SessionOptions? _lastStart;
    private List<RECT> _exclusions = new();
    private Dictionary<string, bool> _available = new();
    private bool _quit;
    private int _deviceRecoveries;
    private readonly Stopwatch _parentCheck = Stopwatch.StartNew();
    private Process? _parent;

    public IpcHost(int parentPid)
    {
        _parentPid = parentPid;
    }

    public int Run()
    {
        CursorManager.RestoreStaleSpeedFile();
        if (_parentPid > 0)
        {
            try { _parent = Process.GetProcessById(_parentPid); }
            catch { Log.Warn("Parent process not found: " + _parentPid); }
        }

        try { _gpu = new GpuDevice(); Log.Info($"D3D11 device: {_gpu.AdapterName}, FL {_gpu.FeatureLevel}"); }
        catch (Exception ex) { _out.Error("D3D11 device creation failed: " + ex.Message, false); }
        _available = AlgorithmProbe.Probe(_gpu, e => _out.LogEvent("warn", "Shader unavailable: " + e));

        _out.Write(w =>
        {
            w.WriteString("event", "ready");
            w.WriteString("version", Program.Version);
            w.WritePropertyName("algorithms");
            Program.WriteAlgorithms(w, _available);
        });

        while (!_quit)
        {
            double waitMs = _session?.WaitMs ?? 1000;
            MessagePump.Wait(_timer, waitMs, _in.EventHandle, _session?.FrameEventHandle ?? IntPtr.Zero);

            while (!_quit && _in.TryDequeue(out var line)) HandleLine(line);
            if (_in.Eof) { Log.Info("stdin closed"); break; }
            if (_quit) break;

            if (_parentCheck.ElapsedMilliseconds >= 1000)
            {
                _parentCheck.Restart();
                if (ParentGone()) { Log.Info("Parent process exited"); break; }
            }

            if (_session != null) TickSession();
        }

        StopSession("user", sendEvent: _session != null);
        return 0;
    }

    private bool ParentGone()
    {
        if (_parent == null) return false;
        try { return _parent.HasExited; } catch { return true; }
    }

    private void TickSession()
    {
        try
        {
            var reason = _session!.Tick();
            if (reason != null) { StopSession(reason, true); return; }
            _session?.MaybeSendStats();
        }
        catch (Exception ex)
        {
            HandleSessionFailure(ex);
        }
    }

    private void HandleSessionFailure(Exception ex)
    {
        bool lost = GpuDevice.IsDeviceLost(ex) || (_gpu?.IsRemoved() ?? true);
        Log.Error("Session failure: " + ex);
        if (lost && _lastStart != null && _deviceRecoveries < 2)
        {
            _deviceRecoveries++;
            _out.Error("GPU device lost, recreating: " + ex.Message, false);
            DisposeSession();
            try { _gpu?.Dispose(); } catch { }
            _gpu = null;
            try
            {
                _gpu = new GpuDevice();
                StartSession(_lastStart, isRecovery: true);
                return;
            }
            catch (Exception ex2)
            {
                _out.Error("GPU recovery failed: " + ex2.Message, false);
            }
        }
        else
        {
            _out.Error(ex.Message, false);
        }
        StopSession("error", true);
    }

    private void HandleLine(string line)
    {
        string cmd = "";
        try
        {
            using var doc = JsonDocument.Parse(line);
            var root = doc.RootElement;
            cmd = root.TryGetProperty("cmd", out var c) ? c.GetString() ?? "" : "";
            switch (cmd)
            {
                case "ping": _out.Simple("pong"); break;
                case "start": CmdStart(root); break;
                case "update": CmdUpdate(root); break;
                case "setExclusionRects": CmdExclusions(root); break;
                case "screenshot": CmdScreenshot(root); break;
                case "stop": StopSession("user", _session != null); break;
                case "quit": _quit = true; break;
                default: _out.Error("Unknown command: " + cmd, false); break;
            }
        }
        catch (JsonException ex) { _out.Error("Bad JSON: " + ex.Message, false); }
        catch (Exception ex)
        {
            Log.Error($"Command '{cmd}' failed: {ex}");
            _out.Error($"Command '{cmd}' failed: {ex.Message}", false);
        }
    }

    // ---- commands ----

    private void CmdStart(JsonElement r)
    {
        var o = new SessionOptions
        {
            Hwnd = new IntPtr(GetLong(r, "hwnd") ?? 0),
            Algorithm = GetString(r, "algorithm") ?? "fsr",
            Sharpness = GetFloat(r, "sharpness") ?? 0.3f,
            ScaleMode = Layout.ParseMode(GetString(r, "scaleMode")),
            CaptureMethod = (GetString(r, "captureMethod") ?? "auto").ToLowerInvariant(),
            DrawCursor = GetBool(r, "drawCursor") ?? true,
            CursorCapture = GetBool(r, "cursorCapture") ?? true,
            AdjustCursorSpeed = GetBool(r, "adjustCursorSpeed") ?? true,
            VSync = GetBool(r, "vsync") ?? true,
            TargetWidth = (int)(GetLong(r, "targetWidth") ?? 0),
            TargetHeight = (int)(GetLong(r, "targetHeight") ?? 0),
        };
        if (r.TryGetProperty("friendlyPids", out var fp) && fp.ValueKind == JsonValueKind.Array)
            foreach (var e in fp.EnumerateArray()) if (e.TryGetInt64(out var pid) && pid > 0) o.FriendlyPids.Add((uint)pid);

        if (_session != null) StopSession("user", true);
        _deviceRecoveries = 0;
        StartSession(o, isRecovery: false);
    }

    private void StartSession(SessionOptions o, bool isRecovery)
    {
        if (!Algorithms.IsKnown(o.Algorithm)) { _out.Error("Unknown algorithm: " + o.Algorithm, false); SendStopped("error"); return; }
        if (_available.TryGetValue(o.Algorithm, out var ok) && !ok) { _out.Error("Algorithm not available on this GPU: " + o.Algorithm, false); SendStopped("error"); return; }
        if (_gpu == null)
        {
            try { _gpu = new GpuDevice(); }
            catch (Exception ex) { _out.Error("D3D11 device creation failed: " + ex.Message, true); SendStopped("error"); return; }
        }
        _lastStart = o.Clone();
        var s = new ScalingSession(_gpu, o, this);
        try
        {
            var info = s.Start();
            s.SetExclusionRects(_exclusions);
            _session = s;
            if (isRecovery) _out.LogEvent("info", "Scaling restarted after GPU device loss");
            Started(info);
        }
        catch (SessionStopException sx)
        {
            s.Dispose();
            if (sx.Reason == "error") _out.Error(sx.Message, false);
            else _out.LogEvent("info", sx.Message);
            SendStopped(sx.Reason);
        }
        catch (Exception ex)
        {
            s.Dispose();
            Log.Error("Start failed: " + ex);
            _out.Error("Start failed: " + ex.Message, false);
            SendStopped("error");
        }
    }

    private void CmdUpdate(JsonElement r)
    {
        if (_lastStart != null)
        {
            // Keep the "last start" options in sync so a GPU-recovery restart uses the updated settings.
            if (GetString(r, "algorithm") is { } a) _lastStart.Algorithm = a;
            if (GetFloat(r, "sharpness") is { } sh) _lastStart.Sharpness = sh;
            if (GetString(r, "scaleMode") is { } m) _lastStart.ScaleMode = Layout.ParseMode(m);
            if (GetLong(r, "targetWidth") is { } tw) _lastStart.TargetWidth = (int)tw;
            if (GetLong(r, "targetHeight") is { } th) _lastStart.TargetHeight = (int)th;
        }
        if (_session == null) { _out.Error("update: no active session", false); return; }
        var alg = GetString(r, "algorithm");
        if (alg != null && !Algorithms.IsKnown(alg)) { _out.Error("Unknown algorithm: " + alg, false); return; }
        if (alg != null && _available.TryGetValue(alg, out var ok) && !ok) { _out.Error("Algorithm not available: " + alg, false); return; }
        string? mode = GetString(r, "scaleMode");
        try
        {
            var info = _session.ApplyUpdate(alg, GetFloat(r, "sharpness"), mode != null ? Layout.ParseMode(mode) : null,
                (int?)GetLong(r, "targetWidth"), (int?)GetLong(r, "targetHeight"));
            Started(info); // re-announce the geometry/algorithm (same shape as the start event)
        }
        catch (Exception ex) { HandleSessionFailure(ex); }
    }

    private void CmdExclusions(JsonElement r)
    {
        var list = new List<RECT>();
        if (r.TryGetProperty("rects", out var arr) && arr.ValueKind == JsonValueKind.Array)
        {
            foreach (var e in arr.EnumerateArray())
            {
                int x = (int)(GetLong(e, "x") ?? 0), y = (int)(GetLong(e, "y") ?? 0), w = (int)(GetLong(e, "w") ?? 0), h = (int)(GetLong(e, "h") ?? 0);
                if (w > 0 && h > 0) list.Add(RECT.FromXYWH(x, y, w, h));
            }
        }
        _exclusions = list;
        _session?.SetExclusionRects(list);
    }

    private void CmdScreenshot(JsonElement r)
    {
        string path = GetString(r, "path") ?? "";
        string? err = null;
        bool ok = false;
        try
        {
            if (string.IsNullOrWhiteSpace(path)) throw new ArgumentException("path is required");
            if (_session == null) throw new InvalidOperationException("no active session");
            _session.Screenshot(path);
            ok = true;
        }
        catch (Exception ex) { err = ex.Message; }
        _out.Write(w =>
        {
            w.WriteString("event", "screenshot");
            w.WriteString("path", path);
            w.WriteBoolean("ok", ok);
            if (err == null) w.WriteNull("error"); else w.WriteString("error", err);
        });
    }

    // ---- session lifecycle ----

    private void StopSession(string reason, bool sendEvent)
    {
        bool had = _session != null;
        DisposeSession();
        if (sendEvent && had) SendStopped(reason);
    }

    private void DisposeSession()
    {
        var s = _session;
        _session = null;
        if (s != null) { try { s.Dispose(); } catch (Exception ex) { Log.Warn("Session dispose: " + ex.Message); } }
        CursorManager.EmergencyRestore();
    }

    private void SendStopped(string reason) => _out.Write(w => { w.WriteString("event", "stopped"); w.WriteString("reason", reason); });

    // ---- ISessionEvents ----
    public void Started(SessionInfo i) => _out.Write(w =>
    {
        w.WriteString("event", "started");
        w.WriteNumber("srcWidth", i.SrcWidth); w.WriteNumber("srcHeight", i.SrcHeight);
        w.WriteNumber("dstX", i.DstX); w.WriteNumber("dstY", i.DstY);
        w.WriteNumber("dstWidth", i.DstWidth); w.WriteNumber("dstHeight", i.DstHeight);
        w.WriteNumber("monitorX", i.MonitorX); w.WriteNumber("monitorY", i.MonitorY);
        w.WriteNumber("monitorWidth", i.MonitorWidth); w.WriteNumber("monitorHeight", i.MonitorHeight);
        w.WriteString("captureMethod", i.CaptureMethod);
        w.WriteString("algorithm", i.Algorithm);
    });

    public void Stats(double captureFps, double presentFps, double monitorHz, double frameTimeMs) => _out.Write(w =>
    {
        w.WriteString("event", "stats");
        w.WriteNumber("captureFps", captureFps);
        w.WriteNumber("presentFps", presentFps);
        w.WriteNumber("monitorHz", monitorHz);
        w.WriteNumber("frameTimeMs", frameTimeMs);
    });

    public void Paused(string reason) => _out.Write(w => { w.WriteString("event", "paused"); w.WriteString("reason", reason); });
    public void Resumed() => _out.Simple("resumed");
    public void Error(string message, bool fatal) => _out.Error(message, fatal);
    void ISessionEvents.Log(string level, string message) { Fluo.Upscaler.Log.Info(message); _out.LogEvent(level, message); }

    // ---- JSON helpers (tolerant: numbers may come as strings) ----
    private static string? GetString(JsonElement r, string name) =>
        r.ValueKind == JsonValueKind.Object && r.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() : null;

    private static long? GetLong(JsonElement r, string name)
    {
        if (r.ValueKind != JsonValueKind.Object || !r.TryGetProperty(name, out var v)) return null;
        if (v.ValueKind == JsonValueKind.Number)
        {
            if (v.TryGetInt64(out var l)) return l;
            if (v.TryGetDouble(out var d)) return (long)d;
        }
        if (v.ValueKind == JsonValueKind.String)
        {
            var s = v.GetString() ?? "";
            if (s.StartsWith("0x", StringComparison.OrdinalIgnoreCase) && long.TryParse(s[2..], System.Globalization.NumberStyles.HexNumber, null, out var hx)) return hx;
            if (long.TryParse(s, out var l2)) return l2;
        }
        return null;
    }

    private static float? GetFloat(JsonElement r, string name)
    {
        if (r.ValueKind != JsonValueKind.Object || !r.TryGetProperty(name, out var v)) return null;
        if (v.ValueKind == JsonValueKind.Number && v.TryGetDouble(out var d)) return (float)d;
        if (v.ValueKind == JsonValueKind.String && float.TryParse(v.GetString(), System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var f)) return f;
        return null;
    }

    private static bool? GetBool(JsonElement r, string name)
    {
        if (r.ValueKind != JsonValueKind.Object || !r.TryGetProperty(name, out var v)) return null;
        return v.ValueKind switch { JsonValueKind.True => true, JsonValueKind.False => false, _ => null };
    }

    public void Dispose()
    {
        DisposeSession();
        _gpu?.Dispose();
        _timer.Dispose();
        _in.Dispose();
    }
}

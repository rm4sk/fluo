using System.Text;
using System.Text.Json;
using Fluo.Upscaler.Cursor;
using Fluo.Upscaler.Effects;
using Fluo.Upscaler.Graphics;
using Fluo.Upscaler.Ipc;
using Fluo.Upscaler.Native;

namespace Fluo.Upscaler;

internal static class Program
{
    public const string Version = "1.0";

    [MTAThread]
    private static int Main(string[] args)
    {
        AppDomain.CurrentDomain.UnhandledException += (_, e) =>
        {
            // Last resort: never leave the user's cursor clipped/hidden or mouse speed changed.
            try { Log.Error("Unhandled: " + e.ExceptionObject); } catch { }
            CursorManager.EmergencyRestore();
            try { EventWriter.TryWriteFatal(e.ExceptionObject?.ToString() ?? "unhandled exception"); } catch { }
        };
        AppDomain.CurrentDomain.ProcessExit += (_, _) => CursorManager.EmergencyRestore();
        TaskScheduler.UnobservedTaskException += (_, e) => { Log.Warn("Unobserved task exception: " + e.Exception); e.SetObserved(); };

        var a = new Args(args);
        try
        {
            if (a.Has("--log")) Log.OpenFile(a.Get("--log")!);
            WinRtInterop.EnsureRoInitialized();

            if (a.Has("--ipc"))
            {
                Log.UseStderr = false;
                using var host = new IpcHost(a.GetInt("--parent-pid", 0));
                return host.Run();
            }
            if (a.Has("--list-algorithms")) return ListAlgorithms();
            if (a.Has("--image")) return OfflineModes.RunImage(a);
            if (a.Has("--capture-test")) return OfflineModes.RunCaptureTest(a);
            if (a.Has("--demo")) return OfflineModes.RunDemo(a);
            if (a.Has("--cursor-test")) return OfflineModes.RunCursorTest(a); // diagnostics only

            Console.Error.WriteLine("Fluo.Upscaler " + Version + "\nUsage:\n" +
                "  --ipc --parent-pid <pid> [--log <file>]\n" +
                "  --list-algorithms\n" +
                "  --image <in.png> --out <out.png> --algorithm <id> --width W --height H [--sharpness 0..1] [--scale-mode fit]\n" +
                "  --capture-test --hwnd <hwnd> --out <out.png> [--capture wgc|gdi] [--algorithm id --width W --height H]\n" +
                "  --demo --hwnd <hwnd> --seconds N [--algorithm id]");
            return 2;
        }
        catch (Exception ex)
        {
            Log.Error(ex.ToString());
            CursorManager.EmergencyRestore();
            return 1;
        }
        finally
        {
            CursorManager.EmergencyRestore();
            Log.Close();
        }
    }

    private static int ListAlgorithms()
    {
        GpuDevice? gpu = null;
        try { gpu = new GpuDevice(); } catch (Exception ex) { Log.Error("D3D11 device creation failed: " + ex.Message); }
        try
        {
            var avail = AlgorithmProbe.Probe(gpu, e => Log.Warn(e));
            var stdout = Console.OpenStandardOutput();
            using var w = new Utf8JsonWriter(stdout);
            WriteAlgorithms(w, avail);
            w.Flush();
            stdout.Write("\n"u8);
            stdout.Flush();
            return 0;
        }
        finally { gpu?.Dispose(); }
    }

    public static void WriteAlgorithms(Utf8JsonWriter w, Dictionary<string, bool> avail)
    {
        w.WriteStartArray();
        foreach (var al in Algorithms.All)
        {
            w.WriteStartObject();
            w.WriteString("id", al.Id);
            w.WriteString("name", al.Name);
            w.WriteString("description", al.Description);
            w.WriteBoolean("available", avail.TryGetValue(al.Id, out var ok) && ok);
            w.WriteEndObject();
        }
        w.WriteEndArray();
    }
}

// Minimal "--key value" / "--flag" parser.
internal sealed class Args
{
    private readonly Dictionary<string, string?> _d = new(StringComparer.OrdinalIgnoreCase);
    public Args(string[] args)
    {
        for (int i = 0; i < args.Length; i++)
        {
            if (!args[i].StartsWith("--")) continue;
            string key = args[i];
            string? v = (i + 1 < args.Length && !args[i + 1].StartsWith("--")) ? args[++i] : null;
            _d[key] = v;
        }
    }
    public bool Has(string k) => _d.ContainsKey(k);
    public string? Get(string k, string? def = null) => _d.TryGetValue(k, out var v) && v != null ? v : def;
    public int GetInt(string k, int def) => int.TryParse(Get(k), out var v) ? v : def;
    public long GetLong(string k, long def)
    {
        var s = Get(k);
        if (s == null) return def;
        if (s.StartsWith("0x", StringComparison.OrdinalIgnoreCase) && long.TryParse(s[2..], System.Globalization.NumberStyles.HexNumber, null, out var hx)) return hx;
        return long.TryParse(s, out var v) ? v : def;
    }
    public float GetFloat(string k, float def) => float.TryParse(Get(k), System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var v) ? v : def;
}

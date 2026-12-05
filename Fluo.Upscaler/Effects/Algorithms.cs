using Fluo.Upscaler.Graphics;
using Vortice.DXGI;

namespace Fluo.Upscaler.Effects;

internal sealed record AlgorithmInfo(string Id, string Name, string Description);

// Algorithm registry: builds concrete pass lists for (source size -> destination size).
internal static class Algorithms
{
    public static readonly AlgorithmInfo[] All =
    {
        new("nearest", "Nearest / Integer", "Pixel-exact nearest-neighbour scaling (best with integer scale mode)."),
        new("bilinear", "Bilinear", "Cheapest smooth scaling."),
        new("bicubic", "Bicubic (Catmull-Rom)", "Sharper than bilinear, mild ringing."),
        new("lanczos", "Lanczos3", "Sharp 6-tap windowed sinc with anti-ringing clamp."),
        new("fsr", "AMD FSR 1.0", "AMD FidelityFX Super Resolution 1.0 (EASU upscaling + RCAS sharpening)."),
        new("anime4k_s", "Anime4K CNN x2 (S)", "Anime4K v3.2 CNN x2 upscaler, small/fast; then Lanczos to the target size."),
        new("anime4k_m", "Anime4K CNN x2 (M)", "Anime4K v3.2 CNN x2 upscaler, medium; then Lanczos to the target size."),
        new("anime4k_l", "Anime4K CNN x2 (L)", "Anime4K v3.2 CNN x2 upscaler, large/best quality; then Lanczos to the target size."),
    };

    public static bool IsKnown(string id) => All.Any(a => a.Id == id);

    private static readonly Dictionary<string, Lazy<List<Anime4KConverter.Pass>>> _anime4k = new()
    {
        ["anime4k_s"] = new(() => Anime4KConverter.Convert(ShaderSources.GetRaw("Anime4K_Upscale_CNN_x2_S.glsl"))),
        ["anime4k_m"] = new(() => Anime4KConverter.Convert(ShaderSources.GetRaw("Anime4K_Upscale_CNN_x2_M.glsl"))),
        ["anime4k_l"] = new(() => Anime4KConverter.Convert(ShaderSources.GetRaw("Anime4K_Upscale_CNN_x2_L.glsl"))),
    };

    private static string Src(string file) => ShaderSources.Get(file);

    // All (source, entry) pairs an algorithm can use — used for the availability check.
    public static IEnumerable<(string name, string source, string entry)> ShaderSet(string id)
    {
        yield return ("Basic.Copy", Src("Basic.hlsl"), "Copy");
        switch (id)
        {
            case "nearest": yield return ("Basic.Nearest", Src("Basic.hlsl"), "Nearest"); break;
            case "bilinear": yield return ("Basic.Bilinear", Src("Basic.hlsl"), "Bilinear"); break;
            case "bicubic": yield return ("Resample.CatmullRom", Src("Resample.hlsl"), "CatmullRom"); break;
            case "lanczos": yield return ("Resample.Lanczos3", Src("Resample.hlsl"), "Lanczos3"); break;
            case "fsr":
                yield return ("FsrEasu", Src("FsrEasu.hlsl"), "main");
                yield return ("FsrRcas", Src("FsrRcas.hlsl"), "main");
                yield return ("Resample.Lanczos3", Src("Resample.hlsl"), "Lanczos3");
                break;
            default:
                if (_anime4k.TryGetValue(id, out var a4k))
                {
                    foreach (var p in a4k.Value) yield return (p.Desc, ShaderSources.Expand(p.Hlsl), "main");
                    yield return ("Resample.Lanczos3", Src("Resample.hlsl"), "Lanczos3");
                    yield return ("Resample.CatmullRom", Src("Resample.hlsl"), "CatmullRom");
                }
                break;
        }
    }

    public static List<PassDesc> Build(string id, int sw, int sh, int dw, int dh, float sharpness)
    {
        var list = new List<PassDesc>();
        switch (id)
        {
            case "nearest":
            case "bilinear":
            case "bicubic":
            case "lanczos":
                list.Add(Resize(id, EffectPipeline.InputName, EffectPipeline.OutputName, sw, sh, dw, dh));
                break;
            case "fsr":
                BuildFsr(list, sw, sh, dw, dh, sharpness);
                break;
            case "anime4k_s":
            case "anime4k_m":
            case "anime4k_l":
                BuildAnime4K(list, id, sw, sh, dw, dh);
                break;
            default:
                throw new ArgumentException("Unknown algorithm: " + id);
        }
        return list;
    }

    // Single resize pass with the given kernel. Identity size becomes a plain copy.
    public static PassDesc Resize(string kind, string input, string output, int sw, int sh, int dw, int dh)
    {
        if (sw == dw && sh == dh && kind != "nearest")
            return new PassDesc { Name = "Copy", Source = () => Src("Basic.hlsl"), Entry = "Copy", Inputs = new[] { input }, Output = output, Width = dw, Height = dh };
        var f = new float[16];
        // Kernel widening when downscaling (acts as anti-aliasing low-pass), capped for performance.
        f[0] = (float)Math.Clamp((double)sw / dw, 1.0, 4.0);
        f[1] = (float)Math.Clamp((double)sh / dh, 1.0, 4.0);
        f[2] = (dw >= sw && dh >= sh) ? 1f : 0f; // anti-ringing only for upscaling
        return kind switch
        {
            "nearest" => new PassDesc { Name = "Nearest", Source = () => Src("Basic.hlsl"), Entry = "Nearest", Inputs = new[] { input }, Output = output, Width = dw, Height = dh },
            "bilinear" => new PassDesc { Name = "Bilinear", Source = () => Src("Basic.hlsl"), Entry = "Bilinear", Inputs = new[] { input }, Output = output, Width = dw, Height = dh },
            "bicubic" => new PassDesc { Name = "CatmullRom", Source = () => Src("Resample.hlsl"), Entry = "CatmullRom", Inputs = new[] { input }, Output = output, Width = dw, Height = dh, FParams = f },
            _ => new PassDesc { Name = "Lanczos3", Source = () => Src("Resample.hlsl"), Entry = "Lanczos3", Inputs = new[] { input }, Output = output, Width = dw, Height = dh, FParams = f },
        };
    }

    private static void BuildFsr(List<PassDesc> list, int sw, int sh, int dw, int dh, float sharpness)
    {
        if (dw < sw || dh < sh)
        {
            // FSR EASU is an upscaler only; downscaling falls back to Lanczos (kernel-widened).
            list.Add(Resize("lanczos", EffectPipeline.InputName, EffectPipeline.OutputName, sw, sh, dw, dh));
            return;
        }
        var easuCon = FsrConstants.EasuCon(sw, sh, sw, sh, dw, dh);
        bool rcas = sharpness > 0.001f;
        list.Add(new PassDesc
        {
            Name = "FSR-EASU", Source = () => Src("FsrEasu.hlsl"), Inputs = new[] { EffectPipeline.InputName },
            Output = rcas ? "easu" : EffectPipeline.OutputName, Width = dw, Height = dh,
            Format = Format.R16G16B16A16_Float, UParams = easuCon,
        });
        if (rcas)
        {
            // sharpness 1 -> 0 stops (max), sharpness -> 0 => up to 2 stops of attenuation.
            float stops = (1f - Math.Clamp(sharpness, 0f, 1f)) * 2f;
            list.Add(new PassDesc
            {
                Name = "FSR-RCAS", Source = () => Src("FsrRcas.hlsl"), Inputs = new[] { "easu" },
                Output = EffectPipeline.OutputName, Width = dw, Height = dh, UParams = FsrConstants.RcasCon(stops),
            });
        }
    }

    private static void BuildAnime4K(List<PassDesc> list, string id, int sw, int sh, int dw, int dh)
    {
        double scale = Math.Max((double)dw / sw, (double)dh / sh);
        if (scale <= 1.2)
        {
            // Same condition as the original "//!WHEN OUTPUT.w MAIN.w / 1.200 >": CNN skipped for small scales.
            list.Add(Resize("lanczos", EffectPipeline.InputName, EffectPipeline.OutputName, sw, sh, dw, dh));
            return;
        }
        int stages = scale > 2.4 ? 2 : 1;
        var a4k = _anime4k[id].Value;
        string main = EffectPipeline.InputName;
        int mw = sw, mh = sh;
        for (int s = 0; s < stages; s++)
        {
            var sizes = new Dictionary<string, (int w, int h)> { ["MAIN"] = (mw, mh) };
            string Map(string n) => n == "MAIN" ? main : $"a4k{s}_{n}";
            string outMain = $"a4k{s}_MAIN";
            foreach (var p in a4k)
            {
                int w = Anime4KConverter.EvalSize(p.WidthExpr, n => sizes[n]);
                int h = Anime4KConverter.EvalSize(p.HeightExpr, n => sizes[n]);
                string hlsl = p.Hlsl;
                list.Add(new PassDesc
                {
                    Name = $"{p.Desc} [stage {s + 1}]",
                    Source = () => ShaderSources.Expand(hlsl),
                    Inputs = p.Binds.Select(Map).ToArray(),
                    Output = p.Save == "MAIN" ? outMain : Map(p.Save),
                    Width = w, Height = h, Format = Format.R16G16B16A16_Float,
                });
                if (p.Save != "MAIN") sizes[p.Save] = (w, h);
                else { mw = w; mh = h; }
            }
            main = outMain;
        }
        // Final resize of the CNN result to the destination: Lanczos when still upscaling, Catmull-Rom when shrinking.
        string kind = (dw >= mw && dh >= mh) ? "lanczos" : "bicubic";
        list.Add(Resize(kind, main, EffectPipeline.OutputName, mw, mh, dw, dh));
    }
}

// CPU ports of FsrEasuCon / FsrRcasCon from ffx_fsr1.h (constants are float bit patterns in uint4s).
internal static class FsrConstants
{
    private static uint U(float f) => BitConverter.SingleToUInt32Bits(f);

    public static uint[] EasuCon(float inVpX, float inVpY, float inSizeX, float inSizeY, float outX, float outY)
    {
        var c = new uint[16];
        // con0: output integer position -> viewport pixel position
        c[0] = U(inVpX * (1f / outX));
        c[1] = U(inVpY * (1f / outY));
        c[2] = U(0.5f * inVpX * (1f / outX) - 0.5f);
        c[3] = U(0.5f * inVpY * (1f / outY) - 0.5f);
        // con1: viewport pixel -> normalized image space; gather offsets
        c[4] = U(1f / inSizeX);
        c[5] = U(1f / inSizeY);
        c[6] = U(1f * (1f / inSizeX));
        c[7] = U(-1f * (1f / inSizeY));
        // con2
        c[8] = U(-1f * (1f / inSizeX));
        c[9] = U(2f * (1f / inSizeY));
        c[10] = U(1f * (1f / inSizeX));
        c[11] = U(2f * (1f / inSizeY));
        // con3
        c[12] = U(0f * (1f / inSizeX));
        c[13] = U(4f * (1f / inSizeY));
        c[14] = 0; c[15] = 0;
        return c;
    }

    // sharpnessStops: 0 = maximum sharpness, N = N stops (halvings) less.
    public static uint[] RcasCon(float sharpnessStops)
    {
        var c = new uint[16];
        float s = MathF.Pow(2f, -sharpnessStops);
        c[0] = U(s);
        // con[1] holds packed halves for the FP16 path (unused by the 32-bit path we compile).
        Half h = (Half)s;
        ushort hb = BitConverter.HalfToUInt16Bits(h);
        c[1] = (uint)hb | ((uint)hb << 16);
        return c;
    }
}

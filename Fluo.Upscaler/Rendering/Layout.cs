using Fluo.Upscaler.Native;

namespace Fluo.Upscaler.Rendering;

internal enum ScaleMode { Fit, Integer, Stretch, Fill }

// Computes where the scaled image goes on the output surface.
internal static class Layout
{
    public static ScaleMode ParseMode(string? s) => (s ?? "fit").ToLowerInvariant() switch
    {
        "integer" => ScaleMode.Integer,
        "stretch" => ScaleMode.Stretch,
        "fill" => ScaleMode.Fill,
        _ => ScaleMode.Fit,
    };

    public static string ModeName(ScaleMode m) => m.ToString().ToLowerInvariant();

    // Box = the area inside the surface the image is fitted to: whole surface, or targetW x targetH centered (clamped).
    public static RECT ComputeBox(int surfW, int surfH, int targetW, int targetH)
    {
        int bw = targetW > 0 ? Math.Min(targetW, surfW) : surfW;
        int bh = targetH > 0 ? Math.Min(targetH, surfH) : surfH;
        return RECT.FromXYWH((surfW - bw) / 2, (surfH - bh) / 2, bw, bh);
    }

    // Destination rectangle of the scaled image (may extend beyond the box in Fill mode — it is cropped later).
    public static RECT ComputeDest(int sw, int sh, RECT box, ScaleMode mode)
    {
        int bw = box.Width, bh = box.Height;
        double sx = (double)bw / sw, sy = (double)bh / sh;
        int dw, dh;
        switch (mode)
        {
            case ScaleMode.Stretch:
                dw = bw; dh = bh; break;
            case ScaleMode.Fill:
                {
                    double s = Math.Max(sx, sy);
                    dw = Math.Max(1, (int)Math.Round(sw * s)); dh = Math.Max(1, (int)Math.Round(sh * s));
                    if (Math.Abs(dw - bw) <= 1) dw = bw;
                    if (Math.Abs(dh - bh) <= 1) dh = bh;
                    break;
                }
            case ScaleMode.Integer:
                {
                    int k = (int)Math.Floor(Math.Min(sx, sy));
                    if (k >= 1) { dw = sw * k; dh = sh * k; break; }
                    goto default; // source larger than the box: fall back to fit (downscale)
                }
            default:
                {
                    double s = Math.Min(sx, sy);
                    dw = Math.Max(1, (int)Math.Round(sw * s)); dh = Math.Max(1, (int)Math.Round(sh * s));
                    // snap rounding errors to the box edges
                    if (Math.Abs(dw - bw) <= 1) dw = bw;
                    if (Math.Abs(dh - bh) <= 1) dh = bh;
                    break;
                }
        }
        return RECT.FromXYWH(box.Left + (bw - dw) / 2, box.Top + (bh - dh) / 2, dw, dh);
    }
}

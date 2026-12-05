using System.Runtime.InteropServices;
using Fluo.Upscaler.Native;

namespace Fluo.Upscaler.Cursor;

// HCURSOR -> premultiplied BGRA image + optional invert mask.
// The cursor is drawn with DrawIconEx onto black and onto white backgrounds:
//   normal pixel:  onBlack = a*C, onWhite = a*C + (1-a)  =>  a = 1 - (onWhite - onBlack), premultiplied color = onBlack
//   XOR/invert pixel (monochrome cursors): onBlack = white, onWhite = black  =>  onWhite < onBlack
internal sealed class CursorImage
{
    public required int Width, Height, HotX, HotY;
    public required byte[] Color;    // premultiplied BGRA
    public byte[]? Invert;           // BGRA, R=G=B=mask, or null if the cursor has no inverting pixels

    public static CursorImage? FromHandle(IntPtr hCursor)
    {
        if (!Win32.GetIconInfo(hCursor, out var ii)) return null;
        try
        {
            int w, h;
            if (ii.hbmColor != IntPtr.Zero && Win32.GetObjectW(ii.hbmColor, Marshal.SizeOf<BITMAP>(), out var bc) != 0)
            { w = bc.bmWidth; h = bc.bmHeight; }
            else if (ii.hbmMask != IntPtr.Zero && Win32.GetObjectW(ii.hbmMask, Marshal.SizeOf<BITMAP>(), out var bm) != 0)
            { w = bm.bmWidth; h = bm.bmHeight / 2; } // monochrome: AND mask on top of XOR mask
            else return null;
            if (w <= 0 || h <= 0 || w > 512 || h > 512) return null;

            var onBlack = Render(hCursor, w, h, 0x00000000);
            var onWhite = Render(hCursor, w, h, 0xFFFFFFFF);
            if (onBlack == null || onWhite == null) return null;

            var color = new byte[w * h * 4];
            byte[]? inv = null;
            for (int i = 0; i < w * h; i++)
            {
                int o = i * 4;
                int bB = onBlack[o], bG = onBlack[o + 1], bR = onBlack[o + 2];
                int wB = onWhite[o], wG = onWhite[o + 1], wR = onWhite[o + 2];
                if (wG + wB + wR < bG + bB + bR - 96) // inverts the background
                {
                    inv ??= new byte[w * h * 4];
                    int m = Math.Clamp(((bR - wR) + (bG - wG) + (bB - wB)) / 3, 0, 255);
                    inv[o] = inv[o + 1] = inv[o + 2] = (byte)m; inv[o + 3] = 255;
                    continue; // color stays transparent
                }
                int a = 255 - Math.Clamp(((wR - bR) + (wG - bG) + (wB - bB)) / 3, 0, 255);
                color[o] = (byte)Math.Min(bB, a);
                color[o + 1] = (byte)Math.Min(bG, a);
                color[o + 2] = (byte)Math.Min(bR, a);
                color[o + 3] = (byte)a;
            }
            return new CursorImage { Width = w, Height = h, HotX = ii.xHotspot, HotY = ii.yHotspot, Color = color, Invert = inv };
        }
        finally
        {
            if (ii.hbmColor != IntPtr.Zero) Win32.DeleteObject(ii.hbmColor);
            if (ii.hbmMask != IntPtr.Zero) Win32.DeleteObject(ii.hbmMask);
        }
    }

    private static unsafe byte[]? Render(IntPtr hCursor, int w, int h, uint fill)
    {
        var screen = Win32.GetDC(IntPtr.Zero);
        var dc = Win32.CreateCompatibleDC(screen);
        Win32.ReleaseDC(IntPtr.Zero, screen);
        var bmi = new BITMAPINFOHEADER { biSize = (uint)Marshal.SizeOf<BITMAPINFOHEADER>(), biWidth = w, biHeight = -h, biPlanes = 1, biBitCount = 32 };
        var dib = Win32.CreateDIBSection(dc, ref bmi, 0, out var bits, IntPtr.Zero, 0);
        if (dib == IntPtr.Zero) { Win32.DeleteDC(dc); return null; }
        var old = Win32.SelectObject(dc, dib);
        try
        {
            new Span<uint>((void*)bits, w * h).Fill(fill);
            if (!Win32.DrawIconEx(dc, 0, 0, hCursor, w, h, 0, IntPtr.Zero, Win32.DI_NORMAL)) return null;
            Win32.GdiFlush();
            return new ReadOnlySpan<byte>((void*)bits, w * h * 4).ToArray();
        }
        finally
        {
            Win32.SelectObject(dc, old);
            Win32.DeleteObject(dib);
            Win32.DeleteDC(dc);
        }
    }
}

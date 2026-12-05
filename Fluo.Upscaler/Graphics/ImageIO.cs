using Vortice.WIC;

namespace Fluo.Upscaler.Graphics;

// PNG load/save through WIC (Windows Imaging Component). Pixels are BGRA8, top-down, tightly packed.
internal static class ImageIO
{
    public static byte[] LoadBgra(string path, out int width, out int height)
    {
        using var factory = new IWICImagingFactory();
        using var decoder = factory.CreateDecoderFromFileName(path, FileAccess.Read, DecodeOptions.CacheOnDemand);
        using var frame = decoder.GetFrame(0);
        using var conv = factory.CreateFormatConverter();
        conv.Initialize(frame, PixelFormat.Format32bppBGRA).CheckError();
        var size = conv.Size;
        width = size.Width; height = size.Height;
        var data = new byte[width * height * 4];
        conv.CopyPixels((uint)(width * 4), data);
        return data;
    }

    public static void SaveBgraPng(string path, byte[] bgra, int width, int height)
    {
        var dir = Path.GetDirectoryName(Path.GetFullPath(path));
        if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
        using var factory = new IWICImagingFactory();
        using var fs = new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.None);
        using (var encoder = factory.CreateEncoder(ContainerFormat.Png))
        {
            encoder.Initialize(fs, BitmapEncoderCacheOption.NoCache);
            Vortice.WIC.IWICBitmapFrameEncode frame;
            frame = encoder.CreateNewFrame(out SharpGen.Runtime.Win32.IPropertyBag2? bag);
            using (frame)
            {
                frame.Initialize(bag).CheckError();
                frame.SetSize((uint)width, (uint)height).CheckError();
                var fmt = PixelFormat.Format32bppBGRA;
                frame.SetPixelFormat(ref fmt);
                frame.WritePixels((uint)height, (uint)(width * 4), bgra).CheckError();
                frame.Commit();
            }
            bag?.Dispose();
            encoder.Commit();
        }
    }
}

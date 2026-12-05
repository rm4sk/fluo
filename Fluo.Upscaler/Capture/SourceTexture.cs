using Fluo.Upscaler.Graphics;
using Vortice.Direct3D11;
using Vortice.DXGI;

namespace Fluo.Upscaler.Capture;

// BGRA8 texture holding the cropped client area; recreated when the size changes.
internal sealed class SourceTexture : IDisposable
{
    private readonly GpuDevice _gpu;
    public ID3D11Texture2D? Texture { get; private set; }
    public ID3D11ShaderResourceView? Srv { get; private set; }
    public int Width { get; private set; }
    public int Height { get; private set; }

    public SourceTexture(GpuDevice gpu) { _gpu = gpu; }

    public void Ensure(int w, int h)
    {
        if (Texture != null && w == Width && h == Height) return;
        Release();
        Texture = _gpu.CreateTexture(w, h, Format.B8G8R8A8_UNorm, renderTarget: false, shaderResource: true);
        Srv = _gpu.Device.CreateShaderResourceView(Texture, null);
        Width = w; Height = h;
    }

    private void Release()
    {
        Srv?.Dispose(); Srv = null;
        Texture?.Dispose(); Texture = null;
        Width = Height = 0;
    }

    public void Dispose() => Release();
}

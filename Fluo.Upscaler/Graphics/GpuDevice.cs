using Vortice.Direct3D;
using Vortice.Direct3D11;
using Vortice.DXGI;

namespace Fluo.Upscaler.Graphics;

// D3D11 device + shared GPU objects (fullscreen-triangle VS, samplers, compiled shader cache).
internal sealed class GpuDevice : IDisposable
{
    public ID3D11Device Device { get; }
    public ID3D11DeviceContext Context { get; }
    public ID3D11VertexShader FullscreenVS { get; }
    public ID3D11SamplerState PointClamp { get; }
    public ID3D11SamplerState LinearClamp { get; }
    public FeatureLevel FeatureLevel { get; }
    public string AdapterName { get; } = "";

    private readonly Dictionary<string, ID3D11PixelShader> _psCache = new();
    private bool _disposed;

    public GpuDevice()
    {
        var levels = new[] { FeatureLevel.Level_11_1, FeatureLevel.Level_11_0 };
        var flags = DeviceCreationFlags.BgraSupport;
        D3D11.D3D11CreateDevice(IntPtr.Zero, DriverType.Hardware, flags, levels, out var dev, out var fl, out var ctx).CheckError();
        Device = dev!;
        Context = ctx!;
        FeatureLevel = fl;

        // WGC delivers frames from its own threads using our device.
        using (var mt = Device.QueryInterfaceOrNull<ID3D11Multithread>())
            mt?.SetMultithreadProtected(true);

        try
        {
            using var dxgiDev = Device.QueryInterface<IDXGIDevice>();
            using var adapter = dxgiDev.GetAdapter();
            AdapterName = adapter.Description.Description;
        }
        catch { }

        var vsCode = ShaderCompiler.Compile(ShaderSources.Get("Common.hlsl"), "VSMain", "vs_5_0", "Common.hlsl");
        FullscreenVS = Device.CreateVertexShader(vsCode);
        PointClamp = Device.CreateSamplerState(SamplerDescription.PointClamp);
        LinearClamp = Device.CreateSamplerState(SamplerDescription.LinearClamp);
    }

    // Compiles (or takes from cache) a pixel shader and creates it on this device.
    public ID3D11PixelShader GetPixelShader(string source, string debugName, string entry = "main")
    {
        string key = ShaderCompiler.Hash(source + "|" + entry);
        lock (_psCache)
        {
            if (_psCache.TryGetValue(key, out var ps)) return ps;
        }
        var code = ShaderCompiler.Compile(source, entry, "ps_5_0", debugName);
        var shader = Device.CreatePixelShader(code);
        lock (_psCache)
        {
            if (_psCache.TryGetValue(key, out var existing)) { shader.Dispose(); return existing; }
            _psCache[key] = shader;
        }
        return shader;
    }

    public ID3D11Texture2D CreateTexture(int w, int h, Format format, bool renderTarget = true, bool shaderResource = true)
    {
        var bind = BindFlags.None;
        if (renderTarget) bind |= BindFlags.RenderTarget;
        if (shaderResource) bind |= BindFlags.ShaderResource;
        var desc = new Texture2DDescription(format, (uint)Math.Max(1, w), (uint)Math.Max(1, h), 1, 1, bind, ResourceUsage.Default, CpuAccessFlags.None, 1, 0, ResourceOptionFlags.None);
        return Device.CreateTexture2D(desc);
    }

    // Reads a BGRA8 texture back to CPU (tightly packed, alpha forced to 255).
    public byte[] ReadBackBgra(ID3D11Texture2D tex, out int width, out int height)
    {
        var d = tex.Description;
        width = (int)d.Width; height = (int)d.Height;
        var sd = new Texture2DDescription(d.Format, d.Width, d.Height, 1, 1, BindFlags.None, ResourceUsage.Staging, CpuAccessFlags.Read, 1, 0, ResourceOptionFlags.None);
        using var staging = Device.CreateTexture2D(sd);
        Context.CopyResource(staging, tex);
        var map = Context.Map(staging, 0, MapMode.Read, Vortice.Direct3D11.MapFlags.None);
        var result = new byte[width * height * 4];
        try
        {
            unsafe
            {
                byte* src = (byte*)map.DataPointer;
                fixed (byte* dst = result)
                {
                    for (int y = 0; y < height; y++)
                        Buffer.MemoryCopy(src + (long)y * map.RowPitch, dst + (long)y * width * 4, width * 4, width * 4);
                }
            }
        }
        finally { Context.Unmap(staging, 0); }
        for (int i = 3; i < result.Length; i += 4) result[i] = 255;
        return result;
    }

    public static bool IsDeviceLost(Exception ex)
    {
        if (ex is SharpGen.Runtime.SharpGenException sg)
        {
            uint code = (uint)sg.ResultCode.Code;
            return code == 0x887A0005 /*DEVICE_REMOVED*/ || code == 0x887A0007 /*DEVICE_RESET*/ || code == 0x887A0006 /*DEVICE_HUNG*/ || code == 0x887A0020 /*DRIVER_INTERNAL_ERROR*/;
        }
        return false;
    }

    public bool IsRemoved()
    {
        try { return Device.DeviceRemovedReason.Failure; } catch { return true; }
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        lock (_psCache)
        {
            foreach (var ps in _psCache.Values) ps.Dispose();
            _psCache.Clear();
        }
        PointClamp.Dispose();
        LinearClamp.Dispose();
        FullscreenVS.Dispose();
        try { Context.ClearState(); Context.Flush(); } catch { }
        Context.Dispose();
        Device.Dispose();
    }
}

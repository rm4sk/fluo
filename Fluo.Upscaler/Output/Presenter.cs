using Fluo.Upscaler.Graphics;
using Vortice.Direct3D11;
using Vortice.DXGI;

namespace Fluo.Upscaler.Output;

// DXGI flip-model swap chain (FLIP_DISCARD, BGRA8) for the output window.
internal sealed class Presenter : IDisposable
{
    private readonly GpuDevice _gpu;
    private readonly IntPtr _hwnd;
    private IDXGISwapChain1 _swapChain;
    private ID3D11Texture2D? _backBuffer;
    private ID3D11RenderTargetView? _rtv;

    public int Width { get; private set; }
    public int Height { get; private set; }
    public ID3D11Texture2D BackBuffer => _backBuffer!;
    public ID3D11RenderTargetView Rtv => _rtv!;

    public Presenter(GpuDevice gpu, IntPtr hwnd, int width, int height)
    {
        _gpu = gpu;
        _hwnd = hwnd;
        Width = width; Height = height;
        using var dxgiDev = gpu.Device.QueryInterface<IDXGIDevice>();
        using var adapter = dxgiDev.GetAdapter();
        using var factory = adapter.GetParent<IDXGIFactory2>();
        var desc = new SwapChainDescription1((uint)width, (uint)height, Format.B8G8R8A8_UNorm, false, Usage.RenderTargetOutput, 2,
            Scaling.Stretch, SwapEffect.FlipDiscard, AlphaMode.Ignore, SwapChainFlags.None);
        _swapChain = factory.CreateSwapChainForHwnd(gpu.Device, hwnd, desc, null, null);
        try { factory.MakeWindowAssociation(hwnd, WindowAssociationFlags.IgnoreAll); } catch { }
        AcquireBuffers();
    }

    private void AcquireBuffers()
    {
        // With flip model in D3D11, buffer 0 always refers to the current back buffer.
        _backBuffer = _swapChain.GetBuffer<ID3D11Texture2D>(0);
        _rtv = _gpu.Device.CreateRenderTargetView(_backBuffer, null);
    }

    private void ReleaseBuffers()
    {
        _gpu.Context.OMSetRenderTargets((ID3D11RenderTargetView)null!, null);
        _rtv?.Dispose(); _rtv = null;
        _backBuffer?.Dispose(); _backBuffer = null;
        _gpu.Context.Flush();
    }

    public void Resize(int width, int height)
    {
        if (width == Width && height == Height) return;
        ReleaseBuffers();
        _swapChain.ResizeBuffers(2, (uint)width, (uint)height, Format.B8G8R8A8_UNorm, SwapChainFlags.None).CheckError();
        Width = width; Height = height;
        AcquireBuffers();
    }

    public void Present(bool vsync)
    {
        var hr = _swapChain.Present(vsync ? 1u : 0u, PresentFlags.None);
        if (hr.Failure && hr.Code != unchecked((int)0x087A0001) /* DXGI_STATUS_OCCLUDED */)
            hr.CheckError();
    }

    public void Dispose()
    {
        ReleaseBuffers();
        _swapChain.Dispose();
    }
}

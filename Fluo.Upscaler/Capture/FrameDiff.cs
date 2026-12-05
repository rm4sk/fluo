using System.Diagnostics;
using Fluo.Upscaler.Graphics;
using Vortice.Direct3D;
using Vortice.Direct3D11;
using Vortice.DXGI;
using Vortice.Mathematics;

namespace Fluo.Upscaler.Capture;

// GPU duplicate-frame detector. WGC re-delivers unchanged window frames whenever DWM recomposes
// (including because of our own presents), which would otherwise create a render feedback loop.
// A pixel shader discards identical pixels and an occlusion query counts the remaining ones.
internal sealed class FrameDiff : IDisposable
{
    private readonly GpuDevice _gpu;
    private readonly ID3D11PixelShader _ps;
    private readonly ID3D11Query _query;
    private ID3D11Texture2D? _rt;
    private ID3D11RenderTargetView? _rtv;
    private int _w, _h;

    public FrameDiff(GpuDevice gpu)
    {
        _gpu = gpu;
        _ps = gpu.GetPixelShader(ShaderSources.Get("Diff.hlsl"), "Diff");
        _query = gpu.Device.CreateQuery(new QueryDescription(QueryType.Occlusion, QueryFlags.None));
    }

    // True if the images differ (or the answer is not known in time).
    public bool Differs(ID3D11ShaderResourceView a, ID3D11ShaderResourceView b, int w, int h)
    {
        if (_rt == null || _w != w || _h != h)
        {
            _rtv?.Dispose(); _rt?.Dispose();
            _rt = _gpu.CreateTexture(w, h, Format.R8_UNorm, renderTarget: true, shaderResource: false);
            _rtv = _gpu.Device.CreateRenderTargetView(_rt, null);
            _w = w; _h = h;
        }
        var ctx = _gpu.Context;
        ctx.IASetPrimitiveTopology(PrimitiveTopology.TriangleList);
        ctx.VSSetShader(_gpu.FullscreenVS);
        ctx.PSSetShader(_ps);
        ctx.OMSetBlendState(null);
        ctx.OMSetRenderTargets(_rtv!, null);
        ctx.RSSetViewport(new Viewport(0, 0, w, h, 0, 1));
        ctx.PSSetShaderResources(0, 2, new[] { a, b });
        ctx.Begin(_query);
        ctx.Draw(3, 0);
        ctx.End(_query);
        ctx.PSSetShaderResources(0, 2, new ID3D11ShaderResourceView[2]);
        ctx.OMSetRenderTargets((ID3D11RenderTargetView)null!, null);

        var sw = Stopwatch.StartNew();
        var spin = new SpinWait();
        while (sw.ElapsedMilliseconds < 20)
        {
            if (ctx.GetData<ulong>(_query, AsyncGetDataFlags.None, out var samples)) return samples > 0;
            spin.SpinOnce(sleep1Threshold: -1);
        }
        return true;
    }

    public void Dispose()
    {
        _rtv?.Dispose(); _rt?.Dispose();
        _query.Dispose();
    }
}

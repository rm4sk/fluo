using Fluo.Upscaler.Graphics;
using Fluo.Upscaler.Native;
using Vortice.Direct3D;
using Vortice.Direct3D11;
using Vortice.Mathematics;

namespace Fluo.Upscaler.Rendering;

internal readonly record struct CursorDraw(ID3D11ShaderResourceView Color, ID3D11ShaderResourceView? Invert, float X, float Y, float W, float H);

// Final composition onto a surface (swap-chain back buffer or offscreen canvas):
// black background, scaled image copied into its (cropped) destination rect, cursor on top.
internal sealed class Compositor : IDisposable
{
    private readonly GpuDevice _gpu;
    private readonly ID3D11PixelShader _cursorNormal, _cursorInvert;
    private readonly ID3D11BlendState _premulBlend, _invertBlend;
    private readonly ID3D11ShaderResourceView?[] _null2 = new ID3D11ShaderResourceView?[2];

    public Compositor(GpuDevice gpu)
    {
        _gpu = gpu;
        var src = ShaderSources.Get("Cursor.hlsl");
        _cursorNormal = gpu.GetPixelShader(src, "Cursor.Normal", "CursorNormal");
        _cursorInvert = gpu.GetPixelShader(src, "Cursor.Invert", "CursorInvert");

        var bd = new BlendDescription();
        bd.RenderTarget[0] = new RenderTargetBlendDescription
        {
            BlendEnable = true,
            SourceBlend = Blend.One, DestinationBlend = Blend.InverseSourceAlpha, BlendOperation = BlendOperation.Add,
            SourceBlendAlpha = Blend.One, DestinationBlendAlpha = Blend.InverseSourceAlpha, BlendOperationAlpha = BlendOperation.Add,
            RenderTargetWriteMask = ColorWriteEnable.All,
        };
        _premulBlend = gpu.Device.CreateBlendState(bd);

        var bi = new BlendDescription();
        bi.RenderTarget[0] = new RenderTargetBlendDescription
        {
            BlendEnable = true,
            SourceBlend = Blend.InverseDestinationColor, DestinationBlend = Blend.InverseSourceColor, BlendOperation = BlendOperation.Add,
            SourceBlendAlpha = Blend.Zero, DestinationBlendAlpha = Blend.One, BlendOperationAlpha = BlendOperation.Add,
            RenderTargetWriteMask = ColorWriteEnable.Red | ColorWriteEnable.Green | ColorWriteEnable.Blue,
        };
        _invertBlend = gpu.Device.CreateBlendState(bi);
    }

    // box/dst are in surface coordinates. image must be BGRA8 of size dst.Width x dst.Height.
    public void Compose(ID3D11Texture2D surface, ID3D11RenderTargetView rtv, int surfW, int surfH, RECT box, RECT dst, ID3D11Texture2D? image, CursorDraw? cursor)
    {
        var ctx = _gpu.Context;
        ctx.ClearRenderTargetView(rtv, new Color4(0f, 0f, 0f, 1f));
        if (image != null)
        {
            var vis = RECT.Intersect(RECT.Intersect(dst, box), new RECT(0, 0, surfW, surfH));
            if (!vis.IsEmpty)
            {
                var srcBox = new Box(vis.Left - dst.Left, vis.Top - dst.Top, 0, vis.Right - dst.Left, vis.Bottom - dst.Top, 1);
                ctx.CopySubresourceRegion(surface, 0, (uint)vis.Left, (uint)vis.Top, 0, image, 0, srcBox);
            }
        }
        if (cursor is { } c) DrawCursorOnly(rtv, c);
    }

    public void DrawCursorOnly(ID3D11RenderTargetView rtv, CursorDraw c)
    {
        var ctx = _gpu.Context;
        {
            ctx.IASetPrimitiveTopology(PrimitiveTopology.TriangleList);
            ctx.VSSetShader(_gpu.FullscreenVS);
            ctx.PSSetSampler(0, _gpu.PointClamp);
            ctx.PSSetSampler(1, _gpu.LinearClamp);
            ctx.OMSetRenderTargets(rtv, null);
            ctx.RSSetViewport(new Viewport(c.X, c.Y, c.W, c.H, 0, 1));
            ctx.PSSetShaderResources(0, 2, new[] { c.Color, c.Invert ?? c.Color });
            ctx.OMSetBlendState(_premulBlend);
            ctx.PSSetShader(_cursorNormal);
            ctx.Draw(3, 0);
            if (c.Invert != null)
            {
                ctx.OMSetBlendState(_invertBlend);
                ctx.PSSetShader(_cursorInvert);
                ctx.Draw(3, 0);
            }
            ctx.OMSetBlendState(null);
            ctx.PSSetShaderResources(0, 2, _null2!);
            ctx.OMSetRenderTargets((ID3D11RenderTargetView)null!, null);
        }
    }

    public void Dispose()
    {
        _premulBlend.Dispose();
        _invertBlend.Dispose();
        // pixel shaders are owned by the GpuDevice cache
    }
}

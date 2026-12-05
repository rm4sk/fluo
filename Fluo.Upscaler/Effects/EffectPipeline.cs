using Fluo.Upscaler.Graphics;
using Vortice.Direct3D;
using Vortice.Direct3D11;
using Vortice.DXGI;
using Vortice.Mathematics;

namespace Fluo.Upscaler.Effects;

// One pixel-shader pass of an effect chain. All sizes are concrete (a pipeline is rebuilt when sizes change).
internal sealed class PassDesc
{
    public required string Name { get; init; }
    public required Func<string> Source { get; init; }   // full HLSL (includes already resolvable by ShaderSources)
    public string Entry { get; init; } = "main";
    public required string[] Inputs { get; init; }        // texture names: "INPUT" = pipeline input, else intermediate
    public required string Output { get; init; }          // intermediate name or "OUTPUT"
    public required int Width { get; init; }
    public required int Height { get; init; }
    public Format Format { get; init; } = Format.R16G16B16A16_Float;
    public uint[] UParams { get; init; } = new uint[16];
    public float[] FParams { get; init; } = new float[16];
}

// Generic multi-pass executor: fullscreen triangle VS + a list of PS passes with named intermediate textures.
// Pipeline input is any SRV ("INPUT"); the final pass writes "OUTPUT" (BGRA8, RT+SRV) of the destination size.
internal sealed class EffectPipeline : IDisposable
{
    public const string InputName = "INPUT";
    public const string OutputName = "OUTPUT";
    public const Format OutputFormat = Format.B8G8R8A8_UNorm;

    private sealed class Target
    {
        public required ID3D11Texture2D Texture;
        public required ID3D11RenderTargetView Rtv;
        public required ID3D11ShaderResourceView Srv;
        public int Width, Height;
    }

    private sealed class CompiledPass
    {
        public required PassDesc Desc;
        public required ID3D11PixelShader Shader;
        public required ID3D11Buffer Constants;
        public required Target Out;
        public required string[] Inputs;
    }

    private readonly GpuDevice _gpu;
    private readonly Dictionary<string, Target> _targets = new();
    private readonly List<CompiledPass> _passes = new();
    private readonly ID3D11ShaderResourceView?[] _nullSrvs = new ID3D11ShaderResourceView?[8];

    public int InputWidth { get; }
    public int InputHeight { get; }
    public int OutputWidth { get; }
    public int OutputHeight { get; }
    public ID3D11Texture2D OutputTexture => _targets[OutputName].Texture;
    public ID3D11ShaderResourceView OutputSrv => _targets[OutputName].Srv;
    public int PassCount => _passes.Count;

    public EffectPipeline(GpuDevice gpu, IReadOnlyList<PassDesc> passes, int inW, int inH)
    {
        _gpu = gpu;
        InputWidth = inW; InputHeight = inH;
        if (passes.Count == 0 || passes[^1].Output != OutputName) throw new ArgumentException("Last pass must write OUTPUT");
        var sizes = new Dictionary<string, (int w, int h)> { [InputName] = (inW, inH) };
        try
        {
            foreach (var p in passes)
            {
                if (!_targets.TryGetValue(p.Output, out var t))
                {
                    var fmt = p.Output == OutputName ? OutputFormat : p.Format;
                    t = CreateTarget(p.Width, p.Height, fmt);
                    _targets[p.Output] = t;
                }
                else if (t.Width != p.Width || t.Height != p.Height)
                    throw new InvalidOperationException($"Texture {p.Output} written with different sizes");
                foreach (var i in p.Inputs)
                {
                    if (!sizes.ContainsKey(i)) throw new InvalidOperationException($"Pass {p.Name}: input {i} not produced yet");
                    if (i == p.Output) throw new InvalidOperationException($"Pass {p.Name} reads its own output");
                }
                sizes[p.Output] = (p.Width, p.Height);

                var cb = BuildConstants(p, sizes);
                var bd = new BufferDescription((uint)(cb.Length * 4), BindFlags.ConstantBuffer, ResourceUsage.Immutable);
                var buf = gpu.Device.CreateBuffer(cb.AsSpan(), bd);
                var ps = gpu.GetPixelShader(p.Source(), p.Name, p.Entry);
                _passes.Add(new CompiledPass { Desc = p, Shader = ps, Constants = buf, Out = t, Inputs = p.Inputs });
            }
            var o = _targets[OutputName];
            OutputWidth = o.Width; OutputHeight = o.Height;
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    // Layout must match cbuffer PassCB in Shaders/Common.hlsl (68 dwords = 272 bytes).
    private static float[] BuildConstants(PassDesc p, Dictionary<string, (int w, int h)> sizes)
    {
        var cb = new float[68];
        cb[0] = p.Width; cb[1] = p.Height; cb[2] = 1f / p.Width; cb[3] = 1f / p.Height;
        for (int i = 0; i < p.Inputs.Length && i < 8; i++)
        {
            var (w, h) = sizes[p.Inputs[i]];
            cb[4 + i * 4] = w; cb[5 + i * 4] = h; cb[6 + i * 4] = 1f / w; cb[7 + i * 4] = 1f / h;
        }
        for (int i = 0; i < 16; i++) cb[36 + i] = BitConverter.UInt32BitsToSingle(p.UParams[i]);
        for (int i = 0; i < 16; i++) cb[52 + i] = p.FParams[i];
        return cb;
    }

    private Target CreateTarget(int w, int h, Format fmt)
    {
        var tex = _gpu.CreateTexture(w, h, fmt);
        return new Target
        {
            Texture = tex,
            Rtv = _gpu.Device.CreateRenderTargetView(tex, null),
            Srv = _gpu.Device.CreateShaderResourceView(tex, null),
            Width = w, Height = h,
        };
    }

    public void Execute(ID3D11ShaderResourceView input)
    {
        var ctx = _gpu.Context;
        ctx.IASetPrimitiveTopology(PrimitiveTopology.TriangleList);
        ctx.VSSetShader(_gpu.FullscreenVS);
        ctx.PSSetSampler(0, _gpu.PointClamp);
        ctx.PSSetSampler(1, _gpu.LinearClamp);
        ctx.OMSetBlendState(null);
        var srvs = new ID3D11ShaderResourceView[8];
        foreach (var p in _passes)
        {
            int n = p.Inputs.Length;
            for (int i = 0; i < n; i++) srvs[i] = p.Inputs[i] == InputName ? input : _targets[p.Inputs[i]].Srv;
            ctx.OMSetRenderTargets(p.Out.Rtv, null);
            ctx.RSSetViewport(new Viewport(0, 0, p.Out.Width, p.Out.Height, 0, 1));
            ctx.PSSetShader(p.Shader);
            ctx.PSSetConstantBuffer(0, p.Constants);
            ctx.PSSetShaderResources(0, (uint)n, srvs);
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, (uint)n, _nullSrvs!);
        }
        ctx.OMSetRenderTargets((ID3D11RenderTargetView)null!, null);
    }

    public void Dispose()
    {
        foreach (var p in _passes) p.Constants.Dispose(); // shaders are owned by GpuDevice cache
        _passes.Clear();
        foreach (var t in _targets.Values) { t.Srv.Dispose(); t.Rtv.Dispose(); t.Texture.Dispose(); }
        _targets.Clear();
    }
}

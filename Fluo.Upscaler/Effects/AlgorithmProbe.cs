using Fluo.Upscaler.Graphics;

namespace Fluo.Upscaler.Effects;

// Determines which algorithms are usable: every shader must compile and be accepted by the device.
// Compilation results are cached on disk (ShaderCompiler), so only the very first run pays the cost.
internal static class AlgorithmProbe
{
    public static Dictionary<string, bool> Probe(GpuDevice? gpu, Action<string>? onError = null)
    {
        var result = new Dictionary<string, bool>();
        if (gpu == null)
        {
            foreach (var a in Algorithms.All) result[a.Id] = false;
            return result;
        }
        var tasks = Algorithms.All.Select(a => Task.Run(() =>
        {
            try
            {
                foreach (var (name, src, entry) in Algorithms.ShaderSet(a.Id))
                    gpu.GetPixelShader(src, name, entry);
                return (a.Id, ok: true);
            }
            catch (Exception ex)
            {
                onError?.Invoke($"{a.Id}: {ex.Message}");
                return (a.Id, ok: false);
            }
        })).ToArray();
        Task.WaitAll(tasks);
        foreach (var t in tasks) result[t.Result.Id] = t.Result.ok;
        return result;
    }
}

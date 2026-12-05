using System.Collections.Concurrent;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using Vortice.D3DCompiler;
using Vortice.Direct3D;

namespace Fluo.Upscaler.Graphics;

// Embedded shader sources (Shaders\*.hlsl, *.h, *.glsl) with a tiny #include resolver.
internal static class ShaderSources
{
    private static readonly ConcurrentDictionary<string, string> _raw = new();
    private static readonly Regex IncludeRx = new(@"^[ \t]*#include[ \t]+""([^""]+)""[ \t]*\r?$", RegexOptions.Multiline | RegexOptions.Compiled);

    public static string GetRaw(string name) => _raw.GetOrAdd(name, n =>
    {
        var asm = Assembly.GetExecutingAssembly();
        using var s = asm.GetManifestResourceStream("Shaders." + n) ?? throw new FileNotFoundException("Embedded shader not found: " + n);
        using var r = new StreamReader(s, Encoding.UTF8);
        return r.ReadToEnd();
    });

    // Source with all #include "x" expanded (each file included at most once).
    public static string Get(string name) => Expand(GetRaw(name), new HashSet<string>(StringComparer.OrdinalIgnoreCase));

    public static string Expand(string src, HashSet<string>? seen = null)
    {
        seen ??= new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        return IncludeRx.Replace(src, m =>
        {
            var inc = m.Groups[1].Value;
            if (!seen.Add(inc)) return "";
            return "\n" + Expand(GetRaw(inc), seen) + "\n";
        });
    }
}

// Runtime HLSL compilation through d3dcompiler_47.dll with a memory + disk bytecode cache.
internal static class ShaderCompiler
{
    private static readonly ConcurrentDictionary<string, byte[]> _mem = new();
    private static readonly string? _diskDir = InitDiskDir();
    private const string CacheVersion = "fluo-shader-v1";

    private static string? InitDiskDir()
    {
        try
        {
            var dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Fluo", "Upscaler", "ShaderCache");
            Directory.CreateDirectory(dir);
            return dir;
        }
        catch { return null; }
    }

    public static string Hash(string s)
    {
        var bytes = SHA256.HashData(Encoding.UTF8.GetBytes(s));
        return Convert.ToHexString(bytes, 0, 16);
    }

    public static byte[] Compile(string source, string entry, string profile, string debugName)
    {
        string key = Hash(CacheVersion + "|" + profile + "|" + entry + "|" + source);
        if (_mem.TryGetValue(key, out var cached)) return cached;

        string? file = _diskDir != null ? Path.Combine(_diskDir, key + ".cso") : null;
        if (file != null)
        {
            try
            {
                if (File.Exists(file))
                {
                    var b = File.ReadAllBytes(file);
                    if (b.Length > 0) { _mem[key] = b; return b; }
                }
            }
            catch { }
        }

        var flags = ShaderFlags.OptimizationLevel3;
        var hr = Compiler.Compile(source, Array.Empty<ShaderMacro>(), null!, entry, debugName, profile, flags, out Blob? blob, out Blob? err);
        try
        {
            if (hr.Failure || blob == null)
            {
                string msg = err != null ? err.AsString() : hr.ToString();
                throw new InvalidOperationException($"Shader '{debugName}' compile failed: {msg}");
            }
            var bytes = blob.AsBytes();
            _mem[key] = bytes;
            if (file != null)
            {
                try
                {
                    var tmp = file + "." + Environment.ProcessId + ".tmp";
                    File.WriteAllBytes(tmp, bytes);
                    File.Move(tmp, file, true);
                }
                catch { }
            }
            return bytes;
        }
        finally
        {
            blob?.Dispose();
            err?.Dispose();
        }
    }
}

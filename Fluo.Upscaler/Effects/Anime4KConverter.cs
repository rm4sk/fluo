using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;

namespace Fluo.Upscaler.Effects;

// Converts Anime4K mpv user-shaders (GLSL "hook" format) into HLSL pixel-shader passes at runtime.
//
// Faithfulness notes:
//  * GLSL mat4(a0..a15) is column-major: column k = a[4k..4k+3]; (M * v) = sum_k column_k * v[k].
//    HLSL float4x4(a0..a15) is row-major: row k = a[4k..4k+3]; mul(v, M) = sum_k v[k] * row_k.
//    Therefore GLSL "mat4(...) * v" == HLSL "mul(v, float4x4(...))" with the same literal order.
//  * X_texOff(off) samples X at HOOKED_pos + off * X_pt; X_tex(pos) samples with bilinear filtering
//    (mpv default), which matters for the residual "MAIN_tex(MAIN_pos)" in the depth-to-space pass
//    (bilinear 2x upsample of the input). Integer texel offsets hit texel centers, so they are exact.
//  * Intermediate textures are RGBA16F like mpv's default FBO format (values can be negative).
internal static class Anime4KConverter
{
    public sealed class Pass
    {
        public required string Desc;
        public required List<string> Binds;
        public required string Save;
        public required string WidthExpr;
        public required string HeightExpr;
        public required string Hlsl;
    }

    private static readonly Regex MatMulRx = new(@"mat4\(([^()]*)\)\s*\*\s*(go_\d+\([^()]*\)|g_\d+)", RegexOptions.Compiled);
    private static readonly Regex ScalarCtorRx = new(@"\b(vec[234])\(\s*([^,()]+?)\s*\)", RegexOptions.Compiled);

    public static List<Pass> Convert(string glsl)
    {
        var passes = new List<Pass>();
        var chunks = Regex.Split(glsl, @"(?=^//!DESC)", RegexOptions.Multiline);
        foreach (var chunk in chunks)
        {
            if (!chunk.StartsWith("//!DESC")) continue;
            string desc = "", save = "", wexpr = "", hexpr = "";
            var binds = new List<string>();
            var code = new StringBuilder();
            foreach (var rawLine in chunk.Split('\n'))
            {
                var line = rawLine.TrimEnd('\r');
                if (line.StartsWith("//!"))
                {
                    int sp = line.IndexOf(' ');
                    string key = sp > 0 ? line[3..sp] : line[3..];
                    string val = sp > 0 ? line[(sp + 1)..].Trim() : "";
                    switch (key)
                    {
                        case "DESC": desc = val; break;
                        case "BIND": binds.Add(val); break;
                        case "SAVE": save = val; break;
                        case "WIDTH": wexpr = val; break;
                        case "HEIGHT": hexpr = val; break;
                        case "HOOK": case "COMPONENTS": case "WHEN": break; // WHEN is decided by our pipeline builder
                        default: throw new NotSupportedException("Unsupported mpv directive: " + key);
                    }
                }
                else code.AppendLine(line);
            }
            if (binds.Count == 0 || binds.Count > 8 || save == "") throw new FormatException("Bad pass: " + desc);
            passes.Add(new Pass
            {
                Desc = desc, Binds = binds, Save = save, WidthExpr = wexpr, HeightExpr = hexpr,
                Hlsl = BuildHlsl(desc, binds, code.ToString()),
            });
        }
        return passes;
    }

    private static string BuildHlsl(string desc, List<string> binds, string body)
    {
        // 1) mat4(...) * x  ->  mul(x, float4x4(...))
        body = MatMulRx.Replace(body, m => $"mul({m.Groups[2].Value}, float4x4({m.Groups[1].Value}))");
        if (body.Contains("mat4")) throw new FormatException("Unconverted mat4 expression in " + desc);
        // 2) single-scalar vector constructors (GLSL vec2(0.5)) -> HLSL casts
        body = ScalarCtorRx.Replace(body, m => $"(({m.Groups[1].Value.Replace("vec", "float")})({m.Groups[2].Value}))");
        // 3) type and function names
        body = Regex.Replace(body, @"\bivec2\b", "int2");
        body = Regex.Replace(body, @"\bivec3\b", "int3");
        body = Regex.Replace(body, @"\bivec4\b", "int4");
        body = Regex.Replace(body, @"\bvec2\b", "float2");
        body = Regex.Replace(body, @"\bvec3\b", "float3");
        body = Regex.Replace(body, @"\bvec4\b", "float4");
        body = Regex.Replace(body, @"\bfract\(", "frac(");
        body = Regex.Replace(body, @"\bmix\(", "lerp(");

        var sb = new StringBuilder();
        sb.AppendLine("// Auto-generated from Anime4K GLSL (MIT, bloc97): " + desc);
        sb.AppendLine("#include \"Common.hlsl\"");
        sb.AppendLine("static float2 g_pos;");
        for (int i = 0; i < binds.Count; i++)
        {
            string n = binds[i];
            sb.AppendLine($"Texture2D {n}_raw : register(t{i});");
            sb.AppendLine($"#define {n}_pos g_pos");
            sb.AppendLine($"#define {n}_size (inSize[{i}].xy)");
            sb.AppendLine($"#define {n}_pt (inSize[{i}].zw)");
            sb.AppendLine($"#define {n}_tex(p) ({n}_raw.SampleLevel(samLinear, (p), 0))");
            sb.AppendLine($"#define {n}_texOff(off) {n}_tex(g_pos + (off) * {n}_pt)");
        }
        sb.AppendLine("#define HOOKED_pos g_pos");
        sb.AppendLine(body);
        sb.AppendLine("float4 main(VSOut i) : SV_TARGET { g_pos = i.uv; return hook(); }");
        return sb.ToString();
    }

    // Evaluates mpv RPN size expressions like "MAIN.w" or "conv2d_last_tf.w 2 *".
    public static int EvalSize(string expr, Func<string, (int w, int h)> sizeOf)
    {
        var stack = new Stack<double>();
        foreach (var tok in expr.Split(' ', StringSplitOptions.RemoveEmptyEntries))
        {
            if (tok is "*" or "/" or "+" or "-")
            {
                double b = stack.Pop(), a = stack.Pop();
                stack.Push(tok switch { "*" => a * b, "/" => a / b, "+" => a + b, _ => a - b });
            }
            else if (tok.EndsWith(".w") || tok.EndsWith(".h"))
            {
                var s = sizeOf(tok[..^2]);
                stack.Push(tok.EndsWith(".w") ? s.w : s.h);
            }
            else stack.Push(double.Parse(tok, CultureInfo.InvariantCulture));
        }
        return (int)Math.Round(stack.Pop());
    }
}

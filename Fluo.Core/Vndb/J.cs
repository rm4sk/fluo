using System.Text.Json;
using System.Text.Json.Nodes;

namespace Fluo.Core.Vndb;

/// <summary>Безопасное чтение значений JsonNode (поля VNDB могут отсутствовать или быть null).</summary>
internal static class J
{
    public static string? S(JsonNode? n)
    {
        if (n is not JsonValue v) return null;
        return v.TryGetValue<string>(out var s) ? s : v.TryGetValue<JsonElement>(out var e) && e.ValueKind == JsonValueKind.String ? e.GetString() : null;
    }

    public static double? D(JsonNode? n)
    {
        if (n is not JsonValue v) return null;
        if (v.TryGetValue<double>(out var d)) return d;
        if (v.TryGetValue<JsonElement>(out var e) && e.ValueKind == JsonValueKind.Number) return e.GetDouble();
        return null;
    }

    public static int? I(JsonNode? n)
    {
        var d = D(n);
        return d.HasValue ? (int)Math.Round(d.Value) : null;
    }
}

// Cursor overlay. The viewport is set to the scaled cursor rectangle.
// t0 = premultiplied BGRA cursor image, t1 = invert mask (monochrome XOR cursors) in .r
#include "Common.hlsl"

Texture2D cursorColor  : register(t0);
Texture2D cursorInvert : register(t1);

// Blend: ONE, INV_SRC_ALPHA (premultiplied alpha).
float4 CursorNormal(VSOut i) : SV_TARGET
{
    return cursorColor.SampleLevel(samLinear, i.uv, 0);
}

// Blend: INV_DEST_COLOR, INV_SRC_COLOR  -> result = m*(1-d) + d*(1-m)  (inverts where m = 1).
float4 CursorInvert(VSOut i) : SV_TARGET
{
    float m = cursorInvert.SampleLevel(samLinear, i.uv, 0).r;
    return float4(m, m, m, 0.0);
}

// Simple resamplers: nearest, bilinear, copy. Entry points: Nearest, Bilinear, Copy.
#include "Common.hlsl"

Texture2D tex0 : register(t0);

float4 Nearest(VSOut i) : SV_TARGET
{
    int2 size = int2(inSize[0].xy);
    int2 p = clamp(int2(floor(i.uv * inSize[0].xy)), int2(0, 0), size - 1);
    return float4(tex0.Load(int3(p, 0)).rgb, 1.0);
}

float4 Bilinear(VSOut i) : SV_TARGET
{
    return float4(saturate(tex0.SampleLevel(samLinear, i.uv, 0).rgb), 1.0);
}

// 1:1 copy (sizes are equal) with saturate + opaque alpha; used to convert float intermediates to BGRA8.
float4 Copy(VSOut i) : SV_TARGET
{
    int2 p = int2(i.pos.xy);
    return float4(saturate(tex0.Load(int3(p, 0)).rgb), 1.0);
}

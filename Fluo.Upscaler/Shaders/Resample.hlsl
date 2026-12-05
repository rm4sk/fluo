// Kernel resamplers (single 2D pass): Lanczos3 (with anti-ringing clamp) and Catmull-Rom bicubic.
// fparams[0].xy = kernel scale per axis (1 for upscaling, srcSize/dstSize when downscaling, so the
//                 kernel acts as a proper low-pass filter);
// fparams[0].z  = anti-ringing strength 0..1 (Lanczos only).
#include "Common.hlsl"

Texture2D tex0 : register(t0);

static const float PI = 3.14159265358979;

float LanczosW(float x)
{
    x = abs(x);
    if (x < 1e-5) return 1.0;
    if (x >= 3.0) return 0.0;
    float px = PI * x;
    return 3.0 * sin(px) * sin(px / 3.0) / (px * px);
}

float CatmullRomW(float x)
{
    x = abs(x);
    if (x < 1.0) return 1.5 * x * x * x - 2.5 * x * x + 1.0;
    if (x < 2.0) return -0.5 * x * x * x + 2.5 * x * x - 4.0 * x + 2.0;
    return 0.0;
}

float3 LoadClamped(int2 p, int2 size)
{
    return tex0.Load(int3(clamp(p, int2(0, 0), size - 1), 0)).rgb;
}

#define RESAMPLE_BODY(KERNEL, RADIUS)                                                     \
    int2 size = int2(inSize[0].xy);                                                       \
    float2 ks = max(fparams[0].xy, float2(1.0, 1.0));                                     \
    float2 p = i.uv * inSize[0].xy - 0.5;   /* position in texel-center coordinates */  \
    float2 b = floor(p);                                                                  \
    float2 f = p - b;                                                                     \
    int2 ib = int2(b);                                                                    \
    int2 r = int2(ceil(RADIUS * ks));                                                     \
    float3 acc = 0; float wsum = 0;                                                       \
    [loop] for (int y = 1 - r.y; y <= r.y; y++)                                           \
    {                                                                                     \
        float wy = KERNEL((y - f.y) / ks.y);                                              \
        [loop] for (int x = 1 - r.x; x <= r.x; x++)                                       \
        {                                                                                 \
            float w = wy * KERNEL((x - f.x) / ks.x);                                      \
            acc += w * LoadClamped(ib + int2(x, y), size);                                \
            wsum += w;                                                                    \
        }                                                                                 \
    }                                                                                     \
    float3 c = acc / max(wsum, 1e-6);

float4 Lanczos3(VSOut i) : SV_TARGET
{
    RESAMPLE_BODY(LanczosW, 3.0)
    // Anti-ringing: clamp to the range of the 2x2 nearest source texels (only meaningful when upscaling).
    float ar = fparams[0].z;
    if (ar > 0.0)
    {
        float3 c00 = LoadClamped(ib, size), c10 = LoadClamped(ib + int2(1, 0), size);
        float3 c01 = LoadClamped(ib + int2(0, 1), size), c11 = LoadClamped(ib + int2(1, 1), size);
        float3 mn = min(min(c00, c10), min(c01, c11));
        float3 mx = max(max(c00, c10), max(c01, c11));
        c = lerp(c, clamp(c, mn, mx), ar);
    }
    return float4(saturate(c), 1.0);
}

float4 CatmullRom(VSOut i) : SV_TARGET
{
    RESAMPLE_BODY(CatmullRomW, 2.0)
    return float4(saturate(c), 1.0);
}

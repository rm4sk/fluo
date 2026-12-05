// AMD FidelityFX Super Resolution 1.0 — RCAS (Robust Contrast Adaptive Sharpening), 32-bit float path.
// uparams[0] = con from FsrRcasCon (x = sharpness as float bits).
#include "Common.hlsl"

#define A_GPU 1
#define A_HLSL 1
#include "ffx_a.h"

Texture2D tex0 : register(t0);

#define FSR_RCAS_F 1
AF4 FsrRcasLoadF(ASU2 p)
{
    int2 size = int2(inSize[0].xy);
    return tex0.Load(int3(clamp(p, int2(0, 0), size - 1), 0));
}
void FsrRcasInputF(inout AF1 r, inout AF1 g, inout AF1 b) { }

#include "ffx_fsr1.h"

float4 main(VSOut i) : SV_TARGET
{
    AF1 r, g, b;
    FsrRcasF(r, g, b, AU2(i.pos.xy), uparams[0]);
    return float4(saturate(float3(r, g, b)), 1.0);
}

// AMD FidelityFX Super Resolution 1.0 — EASU (Edge Adaptive Spatial Upsampling), 32-bit float path.
// uparams[0..3] = con0..con3 computed on the CPU (Effects/FsrConstants.cs, port of FsrEasuCon).
#include "Common.hlsl"

#define A_GPU 1
#define A_HLSL 1
#include "ffx_a.h"

Texture2D tex0 : register(t0);

#define FSR_EASU_F 1
AF4 FsrEasuRF(AF2 p) { return tex0.GatherRed(samLinear, p); }
AF4 FsrEasuGF(AF2 p) { return tex0.GatherGreen(samLinear, p); }
AF4 FsrEasuBF(AF2 p) { return tex0.GatherBlue(samLinear, p); }

#include "ffx_fsr1.h"

float4 main(VSOut i) : SV_TARGET
{
    AF3 c;
    FsrEasuF(c, AU2(i.pos.xy), uparams[0], uparams[1], uparams[2], uparams[3]);
    return float4(c, 1.0);
}

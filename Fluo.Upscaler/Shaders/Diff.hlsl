// Duplicate-frame detection: discards identical pixels; an occlusion query counts the differing ones.
#include "Common.hlsl"

Texture2D texA : register(t0);
Texture2D texB : register(t1);

float4 main(VSOut i) : SV_TARGET
{
    int3 p = int3(i.pos.xy, 0);
    if (all(texA.Load(p).rgb == texB.Load(p).rgb)) discard;
    return 1;
}

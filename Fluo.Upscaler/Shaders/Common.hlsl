// Common declarations shared by all Fluo.Upscaler pixel-shader passes.
// Constant buffer layout must match Effects/EffectPipeline.cs (PassConstants).
#ifndef FLUO_COMMON_HLSL
#define FLUO_COMMON_HLSL

cbuffer PassCB : register(b0)
{
    float4 outSize;     // w, h, 1/w, 1/h of the render target of this pass
    float4 inSize[8];   // per bound input texture: w, h, 1/w, 1/h
    uint4  uparams[4];  // pass-specific integer / bit-cast params (e.g. FSR constants)
    float4 fparams[4];  // pass-specific float params
};

SamplerState samPoint  : register(s0);
SamplerState samLinear : register(s1);

struct VSOut
{
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

// Fullscreen triangle generated from SV_VertexID (no vertex buffer). uv is (0,0) top-left .. (1,1) bottom-right.
VSOut VSMain(uint id : SV_VertexID)
{
    VSOut o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    o.uv = uv;
    return o;
}

#endif

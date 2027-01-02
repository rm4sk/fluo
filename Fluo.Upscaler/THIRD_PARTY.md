# Fluo.Upscaler — third-party components

| Component | Used for | License | Where |
|---|---|---|---|
| AMD FidelityFX Super Resolution 1.0 (`ffx_a.h`, `ffx_fsr1.h`) — Advanced Micro Devices, Inc. | `fsr` algorithm (EASU + RCAS), compiled as HLSL at runtime; constants in `crates/fluo-upscaler/src/effects.rs` | MIT | `Shaders/ffx_a.h`, `Shaders/ffx_fsr1.h`, license: `Shaders/FSR_LICENSE.txt` |
| Anime4K v3.2 `Anime4K_Upscale_CNN_x2_{S,M,L}.glsl` — bloc97 | `anime4k_s/m/l` algorithms; the mpv-hook GLSL is converted to HLSL at runtime (`crates/fluo-upscaler/src/effects/anime.rs`), weights unchanged | MIT | `Shaders/Anime4K_Upscale_CNN_x2_*.glsl`, license: `Shaders/ANIME4K_LICENSE.txt` |
| windows-rs — Microsoft and contributors | Windows APIs and Direct3D bindings | MIT or Apache-2.0 | See Cargo.lock and NOTICES.txt in the portable package |

The original C# dependency list is available in [Fluo v1.7.1](https://github.com/rm4sk/fluo/blob/v1.7.1/Fluo.Upscaler/THIRD_PARTY.md).

System components used at runtime (part of Windows, not redistributed): `d3dcompiler_47.dll`, `d3d11.dll`, `dxgi.dll`, `Magnification.dll`, WIC.

No code from Magpie (GPL-3.0) is used; the scaler, effect pipeline, capture, cursor handling and the
Anime4K GLSL→HLSL conversion are independent implementations.

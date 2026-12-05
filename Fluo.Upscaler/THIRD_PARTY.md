# Fluo.Upscaler — third-party components

| Component | Used for | License | Where |
|---|---|---|---|
| AMD FidelityFX Super Resolution 1.0 (`ffx_a.h`, `ffx_fsr1.h`) — Advanced Micro Devices, Inc. | `fsr` algorithm (EASU + RCAS), compiled as HLSL at runtime; constants ported to C# (`Effects/Algorithms.cs`, `FsrConstants`) | MIT | `Shaders/ffx_a.h`, `Shaders/ffx_fsr1.h`, license: `Shaders/FSR_LICENSE.txt` |
| Anime4K v3.2 `Anime4K_Upscale_CNN_x2_{S,M,L}.glsl` — bloc97 | `anime4k_s/m/l` algorithms; the mpv-hook GLSL is converted to HLSL at runtime (`Effects/Anime4KConverter.cs`), weights unchanged | MIT | `Shaders/Anime4K_Upscale_CNN_x2_*.glsl`, license: `Shaders/ANIME4K_LICENSE.txt` |
| Vortice.Windows (Vortice.Direct3D11, Vortice.DXGI, Vortice.D3DCompiler, Vortice.Direct2D1 for WIC, Vortice.DirectX, Vortice.Mathematics) 3.8.3 — Amer Koleci and contributors | Direct3D 11 / DXGI / D3DCompiler / WIC bindings | MIT | NuGet |
| SharpGen.Runtime / SharpGen.Runtime.COM 2.4.2-beta | dependency of Vortice | MIT | NuGet |
| Microsoft.Windows.SDK.NET (CsWinRT projection) + WinRT.Runtime | Windows.Graphics.Capture | MIT (CsWinRT) / Microsoft SDK license | .NET SDK targeting pack |

System components used at runtime (part of Windows, not redistributed): `d3dcompiler_47.dll`, `d3d11.dll`, `dxgi.dll`, `Magnification.dll`, WIC.

No code from Magpie (GPL-3.0) is used; the scaler, effect pipeline, capture, cursor handling and the
Anime4K GLSL→HLSL conversion are independent implementations.

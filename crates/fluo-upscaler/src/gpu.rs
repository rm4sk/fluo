//! Windows device, shader compilation, and transfer between tightly packed pixels and D3D11.
//! No window or global input state is needed for an off-screen render.
use crate::{
    Result,
    effects::{self, Shader},
    layout::Size,
};
use std::{collections::HashMap, ffi::CString, sync::Arc};
use windows::Win32::Graphics::{
    Direct3D::{
        Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile},
        *,
    },
    Direct3D11::*,
    Dxgi::{Common::*, IDXGIDevice},
};
use windows::core::{Interface, PCSTR, s};

pub mod cache;
pub mod capture;
pub mod cursor;
pub mod output;
mod pipeline;

fn created<T>(obj: Option<T>) -> Result<T> {
    obj.ok_or_else(|| "Missing D3D11 output object".into())
}

fn bytes(blob: &ID3DBlob) -> &[u8] {
    // SAFETY: this immutable compiler blob owns its contiguous bytecode until release.
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}

fn compile(source: &str, entry: &str, profile: PCSTR, label: &str) -> Result<ID3DBlob> {
    let mut code = None;
    let mut errors = None;
    let entry = CString::new(entry)?;
    // SAFETY: the UTF-8 source and NUL-terminated entry are live throughout compilation.
    // Includes are already expanded, so the compiler never opens files.
    let result = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR::null(),
            None,
            None,
            PCSTR(entry.as_ptr().cast()),
            profile,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    if let Err(hr) = result {
        let detail = errors
            .as_ref()
            .map(|b| {
                String::from_utf8_lossy(bytes(b))
                    .trim_end_matches('\0')
                    .to_owned()
            })
            .unwrap_or_default();
        return Err(format!("HLSL {label}: {hr} {detail}").into());
    }
    created(code)
}

struct Texture {
    resource: ID3D11Texture2D,
    size: Size,
}

type ShaderKey = (Arc<str>, &'static str);

pub struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vertex: ID3D11VertexShader,
    samplers: [Option<ID3D11SamplerState>; 2],
    shaders: HashMap<ShaderKey, ID3D11PixelShader>,
}

impl Gpu {
    pub fn new() -> Result<Self> {
        let mut device = None;
        let mut context = None;
        // SAFETY: native hardware adapter, valid feature slice, and distinct output pointers.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let device = created(device)?;
        let context = created(context)?;
        // SAFETY: the context is live and receives frames from free-threaded WGC.
        unsafe {
            if let Ok(mt) = context.cast::<ID3D11Multithread>() {
                let _ = mt.SetMultithreadProtected(true);
            }
        }
        let vertex = cache::create(effects::COMMON, "VSMain", "Common", true, |code| {
            let mut vertex = None;
            // SAFETY: pass the complete bytecode slice and keep it alive until D3D validation.
            unsafe {
                device.CreateVertexShader(code, None, Some(&mut vertex))?;
            }
            created(vertex)
        })?;
        let sampler = |filter| -> Result<_> {
            let desc = D3D11_SAMPLER_DESC {
                Filter: filter,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxAnisotropy: 1,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut state = None;
            // SAFETY: descriptor and output live for this call.
            unsafe {
                device.CreateSamplerState(&desc, Some(&mut state))?;
            }
            Ok(Some(created(state)?))
        };
        let samplers = [
            sampler(D3D11_FILTER_MIN_MAG_MIP_POINT)?,
            sampler(D3D11_FILTER_MIN_MAG_MIP_LINEAR)?,
        ];
        Ok(Self {
            device,
            context,
            vertex,
            samplers,
            shaders: HashMap::new(),
        })
    }

    pub fn adapter(&self) -> Result<String> {
        let dxgi = self.device.cast::<IDXGIDevice>()?;
        // SAFETY: this is the adapter of the same live D3D11 device.
        let desc = unsafe { dxgi.GetAdapter()?.GetDesc()? };
        let name = &desc.Description;
        Ok(String::from_utf16_lossy(
            &name[..name.iter().position(|&x| x == 0).unwrap_or(name.len())],
        ))
    }

    pub fn shader(&mut self, shader: &Shader) -> Result<ID3D11PixelShader> {
        // Layer descriptions in the CNNs can repeat with different weights.
        let key = (shader.source.clone(), shader.entry);
        if let Some(ps) = self.shaders.get(&key) {
            return Ok(ps.clone());
        }
        let ps = cache::create(&shader.source, shader.entry, &shader.name, false, |code| {
            let mut ps = None;
            // SAFETY: pass the complete bytecode slice and keep it alive until D3D validation.
            unsafe {
                self.device.CreatePixelShader(code, None, Some(&mut ps))?;
            }
            created(ps)
        })?;
        self.shaders.insert(key, ps.clone());
        Ok(ps)
    }

    pub fn removed(&self) -> bool {
        // SAFETY: a read-only status call, including after device loss.
        unsafe { self.device.GetDeviceRemovedReason().is_err() }
    }

    fn texture(&self, size: Size, format: DXGI_FORMAT, bindings: u32) -> Result<Texture> {
        let mut tex = None;
        let staging = bindings == 0;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.w,
            Height: size.h,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: if staging {
                D3D11_USAGE_STAGING
            } else {
                D3D11_USAGE_DEFAULT
            },
            CPUAccessFlags: if staging {
                D3D11_CPU_ACCESS_READ.0 as u32
            } else {
                0
            },
            BindFlags: bindings,
            ..Default::default()
        };
        // SAFETY: no initial data. D3D validates the single-sample texture description.
        unsafe {
            self.device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        }
        Ok(Texture {
            resource: created(tex)?,
            size,
        })
    }

    fn view(&self, texture: &Texture) -> Result<ID3D11ShaderResourceView> {
        let mut view = None;
        // SAFETY: the view inherits the concrete texture format.
        unsafe {
            self.device
                .CreateShaderResourceView(&texture.resource, None, Some(&mut view))?;
        }
        created(view)
    }

    fn upload(&self, rgba: &[u8], size: Size) -> Result<Texture> {
        if rgba.len() != size.pixels() * 4 {
            return Err("Expected tightly packed RGBA8".into());
        }
        let tex = self.texture(
            size,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
        )?;
        // The reference, WGC and the compositor use native BGRA surfaces.
        let mut bgra = rgba.to_vec();
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        // SAFETY: length equals row pitch times height. UpdateSubresource copies before returning.
        unsafe {
            self.context.UpdateSubresource(
                &tex.resource,
                0,
                None,
                bgra.as_ptr().cast(),
                size.w * 4,
                0,
            );
        }
        Ok(tex)
    }

    fn download(&self, tex: &Texture) -> Result<Vec<u8>> {
        let size = tex.size;
        let staging = self.texture(size, DXGI_FORMAT_B8G8R8A8_UNORM, 0)?;
        let mut rgba = vec![0u8; size.pixels() * 4];
        let stride = size.w as usize * 4;
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: staging and final textures match. Read only the mapped row's active
        // width, skipping padding, and always unmap before releasing the staging resource.
        unsafe {
            self.context.CopyResource(&staging.resource, &tex.resource);
            self.context
                .Map(&staging.resource, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            if map.pData.is_null() || (map.RowPitch as usize) < stride {
                self.context.Unmap(&staging.resource, 0);
                return Err("Invalid mapped row pitch".into());
            }
            for (row, dst) in rgba.chunks_exact_mut(stride).enumerate() {
                let ptr = map.pData.cast::<u8>().add(row * map.RowPitch as usize);
                dst.copy_from_slice(std::slice::from_raw_parts(ptr, stride));
            }
            self.context.Unmap(&staging.resource, 0);
        }
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        Ok(rgba)
    }

    pub fn scale(
        &mut self,
        rgba: &[u8],
        src: Size,
        dst: Size,
        id: &str,
        sharpness: f32,
    ) -> Result<Vec<u8>> {
        let input = self.upload(rgba, src)?;
        let view = self.view(&input)?;
        self.scale_view(&view, src, dst, id, sharpness)
    }

    fn scale_view(
        &mut self,
        view: &ID3D11ShaderResourceView,
        src: Size,
        dst: Size,
        id: &str,
        sharpness: f32,
    ) -> Result<Vec<u8>> {
        let passes = effects::build(id, src, dst, sharpness)?;
        let pipeline = pipeline::Pipeline::new(self, &passes)?;
        pipeline.execute(self, view);
        self.download(pipeline.output())
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: context is live and no caller can still be submitting commands.
        unsafe {
            self.context.ClearState();
            self.context.Flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires a D3D11 hardware device"]
    fn renders_padded_rows_and_preserves_rgba_channel_order() {
        let mut gpu = Gpu::new().unwrap();
        let src = Size::new(3, 1).unwrap();
        let dst = Size::new(6, 2).unwrap();
        let rgb = [0, 5, 199, 0, 9, 92, 181, 255, 255, 12, 199, 127];
        let pixels = gpu.scale(&rgb, src, dst, "nearest", 0.0).unwrap();
        let row = [
            0, 5, 199, 255, 0, 5, 199, 255, 9, 92, 181, 255, 9, 92, 181, 255, 255, 12, 199, 255,
            255, 12, 199, 255,
        ];
        assert_eq!(pixels, row.repeat(2));
        assert!(gpu.scale(&rgb[..6], src, dst, "nearest", 0.0).is_err());
    }
    #[test]
    #[ignore = "Requires a D3D11 hardware device"]
    fn hardware_check_all_effects() {
        let mut gpu = Gpu::new().unwrap();
        let src = Size::new(31, 17).unwrap();
        let dst = Size::new(81, 43).unwrap();
        let rgb = [33, 110, 194, 255].repeat(src.pixels());
        for id in [
            "nearest",
            "bilinear",
            "bicubic",
            "lanczos",
            "fsr",
            "anime4k_s",
            "anime4k_m",
            "anime4k_l",
        ] {
            let pixels = gpu.scale(&rgb, src, dst, id, 0.3).unwrap();
            assert_eq!(pixels.len(), dst.pixels() * 4);
            assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        }
    }
}

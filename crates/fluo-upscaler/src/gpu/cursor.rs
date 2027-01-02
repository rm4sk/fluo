//! Composite premultiplied and monochrome Windows cursors without changing the source frame.
use super::*;
use windows::Win32::UI::WindowsAndMessaging::{
    HCURSOR, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, IDC_WAIT, LoadCursorW,
};

struct Sprite {
    size: Size,
    hot: [u32; 2],
    color: ID3D11ShaderResourceView,
    mask: Option<ID3D11ShaderResourceView>,
}

/// On a black background the RGB triplet is already premultiplied. A lower
/// value on white identifies an XOR pixel (common for I-beam cursors).
fn split(black: &[u8], white: &[u8]) -> (Vec<u8>, Option<Vec<u8>>) {
    let mut color = Vec::with_capacity(black.len());
    let mut mask: Option<Vec<u8>> = None;
    for (i, (b, w)) in black
        .as_chunks::<4>()
        .0
        .iter()
        .zip(white.as_chunks::<4>().0)
        .enumerate()
    {
        let sum = |p: &[u8; 4]| i32::from(p[0]) + i32::from(p[1]) + i32::from(p[2]);
        let diff = sum(w) - sum(b);
        if diff < -96 {
            let m = mask.get_or_insert_with(|| vec![0; black.len()]);
            let v = (-diff / 3) as u8;
            m[i * 4..i * 4 + 4].copy_from_slice(&[v, v, v, 255]);
            color.extend_from_slice(&[0; 4]);
        } else {
            let alpha = 255 - (diff / 3).clamp(0, 255) as u8;
            color.extend_from_slice(&[b[2].min(alpha), b[1].min(alpha), b[0].min(alpha), alpha]);
        }
    }
    (color, mask)
}

impl Sprite {
    fn new(gpu: &Gpu, handle: HCURSOR) -> Result<Self> {
        let img = capture::cursor_bitmap(handle)?;
        let (rgba, mask) = split(&img.black, &img.white);
        let upload = |data: &[u8]| gpu.view(&gpu.upload(data, img.size)?);
        Ok(Self {
            size: img.size,
            hot: img.hotspot,
            color: upload(&rgba)?,
            mask: mask.as_deref().map(upload).transpose()?,
        })
    }
}

struct Layer {
    shader: ID3D11PixelShader,
    blend: ID3D11BlendState,
}
impl Layer {
    fn new(gpu: &mut Gpu, invert: bool) -> Result<Self> {
        let shader = gpu.shader(&Shader::cursor(invert))?;
        let mut desc = D3D11_BLEND_DESC::default();
        desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: if invert {
                D3D11_BLEND_INV_DEST_COLOR
            } else {
                D3D11_BLEND_ONE
            },
            DestBlend: if invert {
                D3D11_BLEND_INV_SRC_COLOR
            } else {
                D3D11_BLEND_INV_SRC_ALPHA
            },
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: if invert {
                D3D11_BLEND_ZERO
            } else {
                D3D11_BLEND_ONE
            },
            DestBlendAlpha: if invert {
                D3D11_BLEND_ONE
            } else {
                D3D11_BLEND_INV_SRC_ALPHA
            },
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: if invert { 7 } else { 15 },
        };
        let mut blend = None;
        // SAFETY: the single enabled target is fully initialized, and D3D copies its description.
        unsafe {
            gpu.device.CreateBlendState(&desc, Some(&mut blend))?;
        }
        Ok(Self {
            shader,
            blend: created(blend)?,
        })
    }
}

pub struct Painter {
    normal: Layer,
    invert: Layer,
    cache: std::collections::VecDeque<(HCURSOR, Sprite)>,
}
impl Painter {
    pub fn new(gpu: &mut Gpu) -> Result<Self> {
        Ok(Self {
            normal: Layer::new(gpu, false)?,
            invert: Layer::new(gpu, true)?,
            cache: Default::default(),
        })
    }
    fn select(&mut self, gpu: &Gpu, handle: HCURSOR) -> Result<[u32; 2]> {
        let sprite = if let Some(index) = self.cache.iter().position(|(id, _)| *id == handle) {
            self.cache.remove(index).unwrap().1
        } else {
            Sprite::new(gpu, handle)?
        };
        let hot = sprite.hot;
        self.cache.push_front((handle, sprite));
        self.cache.truncate(48);
        Ok(hot)
    }

    pub fn draw(
        &mut self,
        gpu: &Gpu,
        rtv: &ID3D11RenderTargetView,
        handle: HCURSOR,
        at: [f32; 2],
        scale: f32,
    ) -> Result<()> {
        let hot = self.select(gpu, handle)?;
        let sprite = &self.cache[0].1;
        let viewport = D3D11_VIEWPORT {
            TopLeftX: at[0] - hot[0] as f32 * scale,
            TopLeftY: at[1] - hot[1] as f32 * scale,
            Width: sprite.size.w as f32 * scale,
            Height: sprite.size.h as f32 * scale,
            MaxDepth: 1.,
            ..Default::default()
        };
        let ctx = &gpu.context;
        // SAFETY: target, shaders and SRVs belong to this device. Release bindings
        // after both passes so neither this nor the next frame samples its output.
        unsafe {
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&gpu.vertex, None);
            ctx.PSSetSamplers(0, Some(&gpu.samplers));
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.RSSetViewports(Some(&[viewport]));
            ctx.PSSetShaderResources(0, Some(&[Some(sprite.color.clone()), sprite.mask.clone()]));
            for layer in
                std::iter::once(&self.normal).chain(sprite.mask.as_ref().map(|_| &self.invert))
            {
                ctx.OMSetBlendState(&layer.blend, None, u32::MAX);
                ctx.PSSetShader(&layer.shader, None);
                ctx.Draw(3, 0);
            }
            ctx.OMSetBlendState(None, None, u32::MAX);
            ctx.PSSetShaderResources(0, Some(&[None, None]));
            ctx.OMSetRenderTargets(None, None);
        }
        Ok(())
    }
}

pub fn diagnostic(path: &std::path::Path) -> Result<()> {
    let mut gpu = Gpu::new()?;
    let size = Size::new(640, 160)?;
    let mut bg = Vec::with_capacity(size.pixels() * 4);
    for y in 0..size.h {
        for x in 0..size.w {
            let v = (x * 255 / (size.w - 1)) as u8;
            bg.extend_from_slice(&[255 - v, if y < size.h / 2 { v } else { 255 - v }, v, 255]);
        }
    }
    let input = gpu.upload(&bg, size)?;
    let canvas = gpu.texture(
        size,
        DXGI_FORMAT_B8G8R8A8_UNORM,
        D3D11_BIND_RENDER_TARGET.0 as u32,
    )?;
    let mut view = None;
    // SAFETY: identical BGRA8 textures and a dedicated offscreen render target.
    unsafe {
        gpu.context.CopyResource(&canvas.resource, &input.resource);
        gpu.device
            .CreateRenderTargetView(&canvas.resource, None, Some(&mut view))?;
    }
    let target = created(view)?;
    let mut painter = Painter::new(&mut gpu)?;
    for (i, id) in [
        IDC_ARROW,
        IDC_IBEAM,
        IDC_WAIT,
        IDC_HAND,
        IDC_SIZEALL,
        IDC_CROSS,
    ]
    .into_iter()
    .enumerate()
    {
        // SAFETY: all six IDs are shared Windows cursors. No system state is modified.
        let handle = unsafe { LoadCursorW(None, id)? };
        let hot = painter.select(&gpu, handle)?;
        let at = [
            (20 + i * 100 + hot[0] as usize * 2) as f32,
            (40 + hot[1] * 2) as f32,
        ];
        painter.draw(&gpu, &target, handle, at, 2.)?;
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    image::save_buffer_with_format(
        path,
        &gpu.download(&canvas)?,
        size.w,
        size.h,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )?;
    Ok(())
}

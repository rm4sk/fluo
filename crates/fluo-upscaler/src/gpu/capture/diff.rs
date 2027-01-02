use super::*;
use windows::Win32::Foundation::{S_FALSE, S_OK};

pub(super) struct Diff {
    shader: ID3D11PixelShader,
    query: ID3D11Query,
    target: Option<(Size, ID3D11RenderTargetView)>,
}

impl Diff {
    pub fn new(gpu: &mut Gpu) -> Result<Self> {
        let shader = gpu.shader(&Shader::difference())?;
        let mut query = None;
        let desc = D3D11_QUERY_DESC {
            Query: D3D11_QUERY_OCCLUSION,
            MiscFlags: 0,
        };
        // SAFETY: the query description and output are valid for this call.
        unsafe {
            gpu.device.CreateQuery(&desc, Some(&mut query))?;
        }
        Ok(Self {
            shader,
            query: created(query)?,
            target: None,
        })
    }

    pub fn changed(
        &mut self,
        gpu: &Gpu,
        old: &ID3D11ShaderResourceView,
        new: &ID3D11ShaderResourceView,
        size: Size,
    ) -> Result<bool> {
        if self.target.as_ref().map(|t| t.0) != Some(size) {
            let t = gpu.texture(
                size,
                DXGI_FORMAT_R8_UNORM,
                D3D11_BIND_RENDER_TARGET.0 as u32,
            )?;
            let mut rtv = None;
            // SAFETY: the view takes a reference to the matching texture.
            unsafe {
                gpu.device
                    .CreateRenderTargetView(&t.resource, None, Some(&mut rtv))?;
            }
            self.target = Some((size, created(rtv)?));
        }
        let target = &self.target.as_ref().unwrap().1;
        let ctx = &gpu.context;
        // SAFETY: all resources belong to this device. The shader discards identical RGB
        // samples, and the query returns one u64 indicating how many samples passed.
        unsafe {
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&gpu.vertex, None);
            ctx.OMSetBlendState(None, None, u32::MAX);
            ctx.PSSetShader(&self.shader, None);
            ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: size.w as f32,
                Height: size.h as f32,
                MaxDepth: 1.,
                ..Default::default()
            }]));
            ctx.PSSetShaderResources(0, Some(&[Some(old.clone()), Some(new.clone())]));
            ctx.Begin(&self.query);
            ctx.Draw(3, 0);
            ctx.End(&self.query);
            ctx.PSSetShaderResources(0, Some(&[None, None]));
            ctx.OMSetRenderTargets(None, None);
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(20) {
            let mut count = 0u64;
            // SAFETY: GetData writes at most the indicated size. Use the raw HRESULT
            // because the generated Result<()> erases the difference between S_OK and S_FALSE.
            let hr = unsafe {
                (ctx.vtable().GetData)(
                    ctx.as_raw(),
                    self.query.as_raw(),
                    (&raw mut count).cast(),
                    8,
                    0,
                )
            };
            match hr {
                S_OK => return Ok(count > 0),
                S_FALSE => std::thread::yield_now(),
                _ => hr.ok()?,
            }
        }
        Ok(true)
    }
}

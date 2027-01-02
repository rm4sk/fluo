use super::*;
use crate::effects::Pass;

struct Stage {
    shader: ID3D11PixelShader,
    inputs: Vec<usize>,
    constants: ID3D11Buffer,
    target: Texture,
    rtv: ID3D11RenderTargetView,
    srv: ID3D11ShaderResourceView,
}

pub(super) struct Pipeline(Vec<Stage>);

impl Pipeline {
    pub(super) fn new(gpu: &mut Gpu, passes: &[Pass]) -> Result<Self> {
        if passes.is_empty() {
            return Err("Empty effect pipeline".into());
        }
        let mut stages = Vec::with_capacity(passes.len());
        for (index, pass) in passes.iter().enumerate() {
            if pass.inputs.len() > 8 || pass.inputs.iter().any(|&i| i > index) {
                return Err("Invalid effect texture dependency".into());
            }
            let format = if index + 1 == passes.len() {
                DXGI_FORMAT_B8G8R8A8_UNORM
            } else {
                DXGI_FORMAT_R16G16B16A16_FLOAT
            };
            let target = gpu.texture(
                pass.size,
                format,
                (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            )?;
            let srv = gpu.view(&target)?;
            let shader = gpu.shader(&pass.shader)?;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of_val(&pass.constants) as u32,
                Usage: D3D11_USAGE_IMMUTABLE,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            let data = D3D11_SUBRESOURCE_DATA {
                pSysMem: pass.constants.as_ptr().cast(),
                ..Default::default()
            };
            let mut buffer = None;
            let mut view = None;
            // SAFETY: render target is typed. The immutable constant buffer copies exactly
            // 68 words from the input pass, and the pass outlives CreateBuffer.
            unsafe {
                gpu.device
                    .CreateRenderTargetView(&target.resource, None, Some(&mut view))?;
                gpu.device
                    .CreateBuffer(&desc, Some(&data), Some(&mut buffer))?;
            }
            stages.push(Stage {
                shader,
                inputs: pass.inputs.clone(),
                constants: created(buffer)?,
                target,
                rtv: created(view)?,
                srv,
            });
        }
        Ok(Self(stages))
    }

    pub(super) fn output(&self) -> &Texture {
        &self.0.last().unwrap().target
    }

    pub(super) fn execute(&self, gpu: &Gpu, source: &ID3D11ShaderResourceView) {
        let ctx = &gpu.context;
        let empty: [Option<ID3D11ShaderResourceView>; 8] = Default::default();
        // SAFETY: views reference this device. Each pass reads only the source and older
        // stages. Unbind before the next draw to prevent read/write aliasing on reuse.
        unsafe {
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&gpu.vertex, None);
            ctx.PSSetSamplers(0, Some(&gpu.samplers));
            ctx.OMSetBlendState(None, None, u32::MAX);
            for stage in &self.0 {
                let size = stage.target.size;
                let mut views = empty.clone();
                let n = stage.inputs.len();
                for (i, &id) in stage.inputs.iter().enumerate() {
                    views[i] = Some(if id == 0 {
                        source.clone()
                    } else {
                        self.0[id - 1].srv.clone()
                    });
                }
                ctx.OMSetRenderTargets(Some(&[Some(stage.rtv.clone())]), None);
                ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    Width: size.w as f32,
                    Height: size.h as f32,
                    MaxDepth: 1.,
                    ..Default::default()
                }]));
                ctx.PSSetShader(&stage.shader, None);
                ctx.PSSetConstantBuffers(0, Some(&[Some(stage.constants.clone())]));
                ctx.PSSetShaderResources(0, Some(&views[..n]));
                ctx.Draw(3, 0);
                ctx.PSSetShaderResources(0, Some(&empty[..n]));
            }
            ctx.OMSetRenderTargets(None, None);
        }
    }
}

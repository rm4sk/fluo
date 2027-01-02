use super::*;
use windows::Graphics::{
    Capture::{
        Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
        GraphicsCaptureSession,
    },
    DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    SizeInt32,
};
use windows::Win32::System::WinRT::{
    Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
    Graphics::Capture::IGraphicsCaptureItemInterop,
};

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
pub(super) struct Wgc {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    device: IDirect3DDevice,
    size: SizeInt32,
    next: Option<Captured>,
    diff: Diff,
}
impl Wgc {
    pub fn new(gpu: &mut Gpu, window: Window) -> Result<Self> {
        if !GraphicsCaptureSession::IsSupported()? {
            return Err("WGC is unavailable".into());
        }
        let factory = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let dxgi = gpu.device.cast::<IDXGIDevice>()?;
        // SAFETY: only the requested window, never a desktop or monitor. Both calls
        // produce independently reference-counted Windows Runtime objects.
        let (device, item) = unsafe {
            (
                CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast::<IDirect3DDevice>()?,
                factory.CreateForWindow::<GraphicsCaptureItem>(window.hwnd())?,
            )
        };
        let size = item.Size()?;
        let diff = Diff::new(gpu)?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, FORMAT, 2, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        let capture = Self {
            session,
            pool,
            device,
            size,
            next: None,
            diff,
        };
        capture.session.StartCapture()?;
        Ok(capture)
    }
    pub fn poll(
        &mut self,
        gpu: &Gpu,
        window: Window,
        current: &mut Option<Captured>,
    ) -> Result<bool> {
        let frame = match self.pool.TryGetNextFrame() {
            Ok(frame) => frame,
            // A successful call with a null COM result means the pool is empty.
            Err(e) if e.code().is_ok() => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        let size = frame.ContentSize();
        let copied = self.copy(gpu, window, &frame);
        frame.Close()?;
        let size = size?;
        if self.size != size && size.Width > 0 && size.Height > 0 {
            self.pool.Recreate(&self.device, FORMAT, 2, size)?;
            self.size = size;
        }
        if !copied? {
            return Ok(false);
        }
        let next = self.next.as_ref().unwrap();
        if let Some(old) = current.as_ref()
            && old.size() == next.size()
            && !self.diff.changed(gpu, &old.view, &next.view, next.size())?
        {
            return Ok(false);
        }
        std::mem::swap(current, &mut self.next);
        Ok(true)
    }

    fn copy(&mut self, gpu: &Gpu, window: Window, frame: &Direct3D11CaptureFrame) -> Result<bool> {
        let size = frame.ContentSize()?;
        if size.Width <= 0 || size.Height <= 0 {
            return Ok(false);
        }
        let access = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: while frame is open the BGRA surface belongs to the free-threaded pool.
        let tex = unsafe {
            let tex = access.GetInterface::<ID3D11Texture2D>()?;
            tex.GetDesc(&mut desc);
            tex
        };
        let extent = Size::new(
            desc.Width.min(size.Width as u32),
            desc.Height.min(size.Height as u32),
        )?;
        let Some((x, y, region)) = crop(window.client()?, window.bounds()?, extent) else {
            return Ok(false);
        };
        let next = ensure(gpu, &mut self.next, region)?;
        let src = D3D11_BOX {
            left: x,
            top: y,
            right: x + region.w,
            bottom: y + region.h,
            front: 0,
            back: 1,
        };
        // SAFETY: crop is clamped to texture bounds and next is allocated at that exact size.
        unsafe {
            gpu.context.CopySubresourceRegion(
                &next.texture.resource,
                0,
                0,
                0,
                0,
                &tex,
                0,
                Some(&src),
            );
        }
        Ok(true)
    }
}

impl Drop for Wgc {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
        let _ = self.device.Close();
    }
}

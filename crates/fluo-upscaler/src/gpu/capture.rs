use super::*;
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::{
        Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        Gdi::ClientToScreen,
    },
    UI::WindowsAndMessaging::{GetClientRect, GetWindowRect, GetWindowThreadProcessId, IsIconic},
};
mod diff;
mod gdi;
pub(super) use gdi::cursor_bitmap;
mod wgc;
use diff::Diff;

#[derive(Clone, Copy)]
pub struct Window {
    handle: isize,
    pub pid: u32,
}
impl Window {
    pub fn new(handle: i64) -> Result<Self> {
        let handle = isize::try_from(handle)?;
        if handle == 0 || handle == -1 {
            return Err("Invalid window".into());
        }
        let mut pid = 0;
        // SAFETY: user32 validates the handle and writes the PID into our local.
        if unsafe { GetWindowThreadProcessId(HWND(handle as _), Some(&mut pid)) } == 0 || pid == 0 {
            return Err("sourceClosed".into());
        }
        Ok(Self { handle, pid })
    }
    pub fn hwnd(self) -> HWND {
        HWND(self.handle as _)
    }
    pub fn valid(self) -> bool {
        Self::new(self.handle as i64).is_ok_and(|w| w.pid == self.pid)
    }
    pub fn minimized(self) -> bool {
        // SAFETY: query only, HWND is never owned.
        unsafe { IsIconic(self.hwnd()).as_bool() }
    }
    pub fn size(self) -> Result<Size> {
        let r = self.client()?;
        Size::new((r.right - r.left) as u32, (r.bottom - r.top) as u32)
    }
    pub fn client(self) -> Result<RECT> {
        if !self.valid() {
            return Err("sourceClosed".into());
        }
        if self.minimized() {
            return Err("sourceMinimized".into());
        }
        let mut r = RECT::default();
        let mut origin = POINT::default();
        // SAFETY: user32 writes to our stack-owned output structures.
        unsafe {
            GetClientRect(self.hwnd(), &mut r)?;
            ClientToScreen(self.hwnd(), &mut origin).ok()?;
        }
        Ok(RECT {
            left: origin.x,
            top: origin.y,
            right: origin.x + r.right,
            bottom: origin.y + r.bottom,
        })
    }
    fn bounds(self) -> Result<RECT> {
        let mut r = RECT::default();
        // SAFETY: EXTENDED_FRAME_BOUNDS returns exactly a RECT.
        unsafe {
            if DwmGetWindowAttribute(
                self.hwnd(),
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut r).cast(),
                std::mem::size_of::<RECT>() as u32,
            )
            .is_err()
            {
                GetWindowRect(self.hwnd(), &mut r)?;
            }
        }
        Ok(r)
    }
}

fn crop(client: RECT, bounds: RECT, extent: Size) -> Option<(u32, u32, Size)> {
    let x = client.left.saturating_sub(bounds.left).max(0) as u32;
    let y = client.top.saturating_sub(bounds.top).max(0) as u32;
    let w = u32::try_from(client.right - client.left)
        .ok()?
        .min(extent.w.checked_sub(x)?);
    let h = u32::try_from(client.bottom - client.top)
        .ok()?
        .min(extent.h.checked_sub(y)?);
    Some((x, y, Size::new(w, h).ok()?))
}

pub struct Captured {
    texture: Texture,
    pub(super) view: ID3D11ShaderResourceView,
}
impl Captured {
    pub fn scaled(&self, gpu: &mut Gpu, dst: Size, id: &str, sharpness: f32) -> Result<Vec<u8>> {
        gpu.scale_view(&self.view, self.size(), dst, id, sharpness)
    }
    pub fn size(&self) -> Size {
        self.texture.size
    }
    pub fn pixels(&self, gpu: &Gpu) -> Result<Vec<u8>> {
        gpu.download(&self.texture)
    }
}
fn ensure<'a>(gpu: &Gpu, slot: &'a mut Option<Captured>, size: Size) -> Result<&'a mut Captured> {
    if slot.as_ref().map(Captured::size) != Some(size) {
        let texture = gpu.texture(
            size,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
        )?;
        let view = gpu.view(&texture)?;
        *slot = Some(Captured { texture, view });
    }
    Ok(slot.as_mut().unwrap())
}

enum Backend {
    Gdi(gdi::Gdi),
    Wgc(Box<wgc::Wgc>),
}
pub struct Capture {
    window: Window,
    method: Backend,
    current: Option<Captured>,
}
impl Capture {
    pub fn new(gpu: &mut Gpu, window: Window, method: &str) -> Result<Self> {
        window.size()?;
        let method = match method {
            "gdi" => Backend::Gdi(gdi::Gdi::new(window)?),
            "wgc" | "auto" => match wgc::Wgc::new(gpu, window) {
                Ok(w) => Backend::Wgc(Box::new(w)),
                Err(_) if method == "auto" => Backend::Gdi(gdi::Gdi::new(window)?),
                Err(e) => return Err(e),
            },
            _ => return Err("Unknown capture method".into()),
        };
        Ok(Self {
            window,
            method,
            current: None,
        })
    }
    pub fn method(&self) -> &'static str {
        match self.method {
            Backend::Gdi(_) => "gdi",
            Backend::Wgc(_) => "wgc",
        }
    }
    pub fn poll(&mut self, gpu: &Gpu) -> Result<bool> {
        if !self.window.valid() {
            return Err("sourceClosed".into());
        }
        if self.window.minimized() {
            return Ok(false);
        }
        let changed = match &mut self.method {
            Backend::Gdi(c) => c.poll(gpu, &mut self.current),
            Backend::Wgc(c) => c.poll(gpu, self.window, &mut self.current),
        }?;
        if !self.window.valid() {
            return Err("sourceClosed".into());
        }
        Ok(changed)
    }
    pub fn frame(&self) -> Option<&Captured> {
        self.current.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crop_removes_nonclient_and_clamps_during_resize() {
        let client = RECT {
            left: -1800,
            top: -51,
            right: -1000,
            bottom: 449,
        };
        let bounds = RECT {
            left: -1808,
            top: -82,
            right: -992,
            bottom: 457,
        };
        let (x, y, size) = crop(client, bounds, Size::new(816, 539).unwrap()).unwrap();
        assert_eq!((x, y, size.pair()), (8, 31, [800, 500]));
        let (x, y, size) = crop(client, bounds, Size::new(808, 425).unwrap()).unwrap();
        assert_eq!((x, y, size.pair()), (8, 31, [800, 394]));
        assert!(crop(client, bounds, Size::new(1, 1).unwrap()).is_none());
    }
    #[test]
    fn invalid_window_never_substitutes_the_desktop() {
        assert!(Window::new(0).is_err());
        assert!(Window::new(-1).is_err());
    }
    #[test]
    #[ignore = "Requires a D3D11 hardware device"]
    fn detects_one_pixel_and_ignores_only_alpha() {
        let mut gpu = Gpu::new().unwrap();
        let mut detector = Diff::new(&mut gpu).unwrap();
        let size = Size::new(37, 13).unwrap();
        let mut data = [9, 44, 66, 100].repeat(size.pixels());
        let make = |data: &[u8]| gpu.view(&gpu.upload(data, size).unwrap()).unwrap();
        let original = make(&data);
        data[3] = 0;
        assert!(
            !detector
                .changed(&gpu, &original, &make(&data), size)
                .unwrap()
        );
        let i = data.len() - 2;
        data[i] += 1;
        assert!(
            detector
                .changed(&gpu, &original, &make(&data), size)
                .unwrap()
        );
    }
}

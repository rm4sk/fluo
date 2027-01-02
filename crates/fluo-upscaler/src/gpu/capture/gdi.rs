use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use windows::Win32::{
    Graphics::Gdi::*,
    Storage::Xps::{PRINT_WINDOW_FLAGS, PW_CLIENTONLY, PrintWindow},
    UI::WindowsAndMessaging::PW_RENDERFULLCONTENT,
};

struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    size: Size,
}

impl Dib {
    fn render_cursor(
        &mut self,
        icon: windows::Win32::UI::WindowsAndMessaging::HICON,
        background: u8,
    ) -> Result<Vec<u8>> {
        use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx};
        let len = self.size.pixels() * 4;
        // SAFETY: this top-down 32-bit bitmap is selected exclusively in our DC.
        // Flush the GDI batch before copying the pixels to owned storage.
        unsafe {
            self.bits.write_bytes(background, len);
            DrawIconEx(
                self.dc,
                0,
                0,
                icon,
                self.size.w as i32,
                self.size.h as i32,
                0,
                None,
                DI_NORMAL,
            )?;
            GdiFlush().ok()?;
            Ok(std::slice::from_raw_parts(self.bits, len).to_vec())
        }
    }

    fn new(size: Size) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.w as i32,
                biHeight: -(size.h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: single-thread ownership, top-down 32bpp DIB. Release on all construction errors.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err("Failed to allocate GDI DC".into());
            }
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                Ok(bitmap) => bitmap,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e.into());
                }
            };
            let old = SelectObject(dc, bitmap.into());
            if old.is_invalid() || bits.is_null() {
                let _ = DeleteDC(dc);
                let _ = DeleteObject(bitmap.into());
                return Err("Failed to select GDI bitmap".into());
            }
            Ok(Self {
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                size,
            })
        }
    }

    fn grab(&mut self, window: Window) -> Result<&[u8]> {
        let full = PRINT_WINDOW_FLAGS(PW_CLIENTONLY.0 | PW_RENDERFULLCONTENT);
        if !window.valid() {
            return Err("sourceClosed".into());
        }
        // SAFETY: this worker owns the DC and its selected bitmap. PrintWindow is
        // synchronous. Only expose the slice until the next exclusive borrow.
        unsafe {
            if !PrintWindow(window.hwnd(), self.dc, full).as_bool()
                && !PrintWindow(window.hwnd(), self.dc, PW_CLIENTONLY).as_bool()
            {
                return Err("GDI capture failed".into());
            }
            let _ = GdiFlush();
            Ok(std::slice::from_raw_parts(
                self.bits,
                self.size.pixels() * 4,
            ))
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: restore the DC before freeing its previous target on this worker.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub(in crate::gpu) struct CursorBitmap {
    pub size: Size,
    pub hotspot: [u32; 2],
    pub black: Vec<u8>,
    pub white: Vec<u8>,
}

pub(in crate::gpu) fn cursor_bitmap(
    handle: windows::Win32::UI::WindowsAndMessaging::HCURSOR,
) -> Result<CursorBitmap> {
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, HICON, ICONINFO};
    struct Icon(ICONINFO);
    impl Drop for Icon {
        fn drop(&mut self) {
            // SAFETY: GetIconInfo gives us independent bitmaps. The shared cursor remains borrowed.
            unsafe {
                for b in [self.0.hbmColor, self.0.hbmMask] {
                    if !b.is_invalid() {
                        let _ = DeleteObject(b.into());
                    }
                }
            }
        }
    }
    let icon = HICON(handle.0);
    let mut raw = ICONINFO::default();
    // SAFETY: both APIs only write to stack storage of the documented size.
    unsafe {
        GetIconInfo(icon, &mut raw)?;
    }
    let info = Icon(raw);
    let mut bmp = BITMAP::default();
    let inspect = |h: HBITMAP, b: &mut BITMAP| {
        let len = std::mem::size_of::<BITMAP>() as i32;
        !h.is_invalid()
            && unsafe { GetObjectW(h.into(), len, Some(std::ptr::from_mut(b).cast())) } == len
    };
    if !inspect(info.0.hbmColor, &mut bmp) {
        if !inspect(info.0.hbmMask, &mut bmp) {
            return Err("Missing cursor bitmap".into());
        }
        bmp.bmHeight /= 2;
    }
    if !(1..=512).contains(&bmp.bmWidth) || !(1..=512).contains(&bmp.bmHeight) {
        return Err("Invalid cursor dimensions".into());
    }
    let size = Size::new(bmp.bmWidth as u32, bmp.bmHeight as u32)?;
    let mut dib = Dib::new(size)?;
    Ok(CursorBitmap {
        size,
        hotspot: [info.0.xHotspot, info.0.yHotspot],
        black: dib.render_cursor(icon, 0)?,
        white: dib.render_cursor(icon, 255)?,
    })
}

struct Frame {
    size: Size,
    bgra: Vec<u8>,
}
pub(super) struct Gdi {
    stop: Arc<AtomicBool>,
    frames: Receiver<Frame>,
}
impl Gdi {
    pub fn new(window: Window) -> Result<Self> {
        let (sender, frames) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        // PrintWindow can block inside the target application. Keep the IPC loop responsive.
        std::thread::Builder::new()
            .name("gdi-client".into())
            .spawn(move || {
                let mut dib: Option<Dib> = None;
                let mut previous = Vec::new();
                while !done.load(Ordering::Acquire) && window.valid() {
                    let start = Instant::now();
                    if let Ok(size) = window.size() {
                        if dib.as_ref().map(|d| d.size) != Some(size) {
                            dib = Dib::new(size).ok();
                            previous.clear();
                        }
                        if let Some(bitmap) = dib.as_mut()
                            && let Ok(pixels) = bitmap.grab(window)
                            && pixels != previous
                            && window.size().ok() == Some(size)
                        {
                            if sender
                                .send(Frame {
                                    size,
                                    bgra: pixels.to_vec(),
                                })
                                .is_err()
                            {
                                break;
                            }
                            previous.clear();
                            previous.extend_from_slice(pixels);
                        }
                    }
                    std::thread::sleep(
                        Duration::from_micros(16667).saturating_sub(start.elapsed()),
                    );
                }
            })?;
        Ok(Self { stop, frames })
    }

    pub fn poll(&self, gpu: &Gpu, slot: &mut Option<Captured>) -> Result<bool> {
        let frame = match self.frames.try_recv() {
            Ok(frame) => frame,
            Err(TryRecvError::Empty) => return Ok(false),
            Err(TryRecvError::Disconnected) => return Err("sourceClosed".into()),
        };
        let dst = ensure(gpu, slot, frame.size)?;
        // SAFETY: DIB has exactly width*height BGRA pixels. The texture is the same size.
        unsafe {
            gpu.context.UpdateSubresource(
                &dst.texture.resource,
                0,
                None,
                frame.bgra.as_ptr().cast(),
                frame.size.w * 4,
                0,
            );
        }
        Ok(true)
    }
}
impl Drop for Gdi {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

use super::*;
use super::{
    capture::{Captured, Window},
    pipeline::Pipeline,
};
use crate::layout::Destination;
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::{Dxgi::*, Gdi::*},
    UI::WindowsAndMessaging::*,
};
use windows::core::w;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Game,
    Friendly,
    OtherMonitor,
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub size: Size,
    pub hz: u32,
}
impl Screen {
    pub fn contains(self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.size.w as i32).contains(&x)
            && (self.y..self.y + self.size.h as i32).contains(&y)
    }

    pub fn from(window: Window) -> Result<Self> {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let mut mode = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        // SAFETY: MONITORINFOEXW has a MONITORINFO prefix. Device name is a
        // NUL-terminated display ID supplied by GetMonitorInfoW.
        let hz = unsafe {
            let monitor = MonitorFromWindow(window.hwnd(), MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &mut info.monitorInfo).ok()?;
            if EnumDisplaySettingsW(
                windows::core::PCWSTR(info.szDevice.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut mode,
            )
            .as_bool()
            {
                mode.dmDisplayFrequency
            } else {
                0
            }
        };
        let r = info.monitorInfo.rcMonitor;
        Ok(Self {
            x: r.left,
            y: r.top,
            size: Size::new((r.right - r.left) as u32, (r.bottom - r.top) as u32)?,
            hz,
        })
    }

    pub fn focus(self, window: Window, friendly: &[u32], paused: bool) -> Focus {
        // SAFETY: foreground inspection is read-only. Focus on another display need
        // not interrupt playback, but only the game itself may resume a paused session.
        unsafe {
            let active = GetForegroundWindow();
            let mut pid = 0;
            GetWindowThreadProcessId(active, Some(&mut pid));
            if active == window.hwnd() || (pid != 0 && pid == window.pid) {
                return Focus::Game;
            }
            if paused {
                return Focus::Lost;
            }
            if active.is_invalid() || pid == std::process::id() || friendly.contains(&pid) {
                return Focus::Friendly;
            }
            // The desktop window spans all monitors; if clicked while the cursor is
            // on another display, keep playback visible on the game's monitor.
            if is_desktop_window(active) {
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() && !self.contains(pt.x, pt.y) {
                    return Focus::OtherMonitor;
                }
                return Focus::Lost;
            }
            let mon = MonitorFromWindow(active, MONITOR_DEFAULTTONULL);
            if !mon.is_invalid()
                && mon != MonitorFromWindow(window.hwnd(), MONITOR_DEFAULTTONEAREST)
            {
                Focus::OtherMonitor
            } else {
                Focus::Lost
            }
        }
    }
}

fn is_desktop_class(class: &str) -> bool {
    matches!(class, "Progman" | "WorkerW")
}

unsafe fn is_desktop_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 32];
    // SAFETY: stack-owned fixed buffer; GetClassNameW returns characters written excluding NUL.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    if len == 0 || len >= buf.len() {
        return false;
    }
    let name = String::from_utf16_lossy(&buf[..len]);
    is_desktop_class(&name)
}

struct Popup(HWND);
impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: this is our own non-activating window, on its creator thread.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

pub struct Output {
    rtv: ID3D11RenderTargetView,
    back: ID3D11Texture2D,
    swap: IDXGISwapChain1,
    popup: Popup,
    visible: bool,
    pub screen: Screen,
}

impl Output {
    pub fn hwnd(&self) -> HWND {
        self.popup.0
    }
    pub fn new(gpu: &Gpu, screen: Screen) -> Result<Self> {
        let dxgi = gpu.device.cast::<IDXGIDevice>()?;
        let size = screen.size;
        // SAFETY: the predefined STATIC window class needs no user-supplied procedure
        // or instance data. It starts hidden and never accepts input or activation.
        let popup = Popup(unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Fluo Upscaler"),
                WS_POPUP,
                screen.x,
                screen.y,
                size.w as i32,
                size.h as i32,
                None,
                None,
                None,
                None,
            )?
        });
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.w,
            Height: size.h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        // SAFETY: the swap chain, window, render target and adapter all share the same device lifetime.
        unsafe {
            SetLayeredWindowAttributes(popup.0, Default::default(), 255, LWA_ALPHA)?;
            let factory = dxgi.GetAdapter()?.GetParent::<IDXGIFactory2>()?;
            let swap = factory.CreateSwapChainForHwnd(&gpu.device, popup.0, &desc, None, None)?;
            let _ = factory.MakeWindowAssociation(popup.0, DXGI_MWA_VALID);
            let back = swap.GetBuffer::<ID3D11Texture2D>(0)?;
            let mut rtv = None;
            gpu.device
                .CreateRenderTargetView(&back, None, Some(&mut rtv))?;
            Ok(Self {
                rtv: created(rtv)?,
                back,
                swap,
                popup,
                visible: false,
                screen,
            })
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            // SAFETY: we own the popup and this only changes its visibility.
            unsafe {
                let _ = ShowWindow(self.popup.0, SW_HIDE);
            }
            self.visible = false;
        }
    }

    pub fn ensure_topmost(&self) {
        if self.visible {
            // SAFETY: thread-owned non-activating popup; keeps the taskbar beneath
            // the upscaled image when focus is on another display.
            unsafe {
                let _ = SetWindowPos(
                    self.popup.0,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    pub fn present(
        &mut self,
        gpu: &Gpu,
        render: &Render,
        vsync: bool,
        pointer: Option<(&mut cursor::Painter, crate::pointer::Snapshot)>,
    ) -> Result<()> {
        let d = render.dst;
        let clip = render.clip;
        let left = d.x.max(clip.left);
        let top = d.y.max(clip.top);
        let right = (d.x + d.size.w as i32).min(clip.right);
        let bottom = (d.y + d.size.h as i32).min(clip.bottom);
        if left >= right || top >= bottom {
            return Err("Empty output region".into());
        }
        let region = D3D11_BOX {
            left: (left - d.x) as u32,
            top: (top - d.y) as u32,
            front: 0,
            right: (right - d.x) as u32,
            bottom: (bottom - d.y) as u32,
            back: 1,
        };
        // SAFETY: the source is BGRA8 and the intersection above bounds both textures.
        unsafe {
            gpu.context
                .ClearRenderTargetView(&self.rtv, &[0., 0., 0., 1.]);
            gpu.context.CopySubresourceRegion(
                &self.back,
                0,
                left as u32,
                top as u32,
                0,
                &render.pipeline.output().resource,
                0,
                Some(&region),
            );
        }
        if let Some((painter, s)) = pointer {
            painter.draw(gpu, &self.rtv, s.handle, s.at, s.scale)?;
        }
        // SAFETY: this window is thread-owned and shown without taking focus.
        unsafe {
            self.swap.Present(vsync as u32, DXGI_PRESENT(0)).ok()?;
            if !self.visible {
                SetWindowPos(
                    self.popup.0,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )?;
                self.visible = true;
            }
        }
        Ok(())
    }
}

pub struct Render {
    pipeline: Pipeline,
    clip: RECT,
    pub src: Size,
    pub dst: Destination,
}

impl Render {
    pub fn geometry(&self, window: Window, screen: Screen) -> Result<crate::pointer::Geometry> {
        let source = window.client()?;
        if source.right <= source.left || source.bottom <= source.top {
            return Err("Empty game client".into());
        }
        let region = |x: i32, y: i32, w: u32, h: u32| RECT {
            left: x,
            top: y,
            right: x + w as i32,
            bottom: y + h as i32,
        };
        let dest = region(
            screen.x + self.dst.x,
            screen.y + self.dst.y,
            self.dst.size.w,
            self.dst.size.h,
        );
        let visible = RECT {
            left: dest.left.max(screen.x + self.clip.left),
            top: dest.top.max(screen.y + self.clip.top),
            right: dest.right.min(screen.x + self.clip.right),
            bottom: dest.bottom.min(screen.y + self.clip.bottom),
        };
        Ok(crate::pointer::Geometry {
            source,
            dest,
            visible,
            screen: region(screen.x, screen.y, screen.size.w, screen.size.h),
        })
    }
    pub fn new(
        gpu: &mut Gpu,
        src: Size,
        canvas: Size,
        opts: &fluo_upscale::Settings,
    ) -> Result<Self> {
        let target = [opts.target_width, opts.target_height];
        let bounds = crate::layout::layout(src, canvas, target, "stretch")?;
        let clip = RECT {
            left: bounds.x,
            top: bounds.y,
            right: bounds.x + bounds.size.w as i32,
            bottom: bounds.y + bounds.size.h as i32,
        };
        let dst = crate::layout::layout(src, canvas, target, &opts.scale_mode)?;
        let passes = effects::build(&opts.algorithm, src, dst.size, opts.sharpness as f32)?;
        let pipeline = Pipeline::new(gpu, &passes)?;
        Ok(Self {
            pipeline,
            clip,
            src,
            dst,
        })
    }
    pub fn draw(&self, gpu: &Gpu, frame: &Captured) -> Result<()> {
        if frame.size() != self.src {
            return Err("Capture size changed".into());
        }
        self.pipeline.execute(gpu, &frame.view);
        Ok(())
    }
    pub fn save(&self, gpu: &Gpu, path: &std::path::Path) -> Result<()> {
        let rgba = gpu.download(self.pipeline.output())?;
        let [w, h] = self.dst.size.pair();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        image::save_buffer_with_format(
            path,
            &rgba,
            w,
            h,
            image::ColorType::Rgba8,
            image::ImageFormat::Png,
        )?;
        Ok(())
    }
}

pub fn dispatch() -> [i32; 2] {
    let mut delta = [0i32; 2];
    let mut msg = MSG::default();
    // SAFETY: dispatch only messages retrieved on this thread. Bound each turn so a
    // busy window cannot starve IPC or the parent process check.
    unsafe {
        for _ in 0..64 {
            if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                break;
            }
            let [x, y] = crate::pointer::motion(&msg);
            delta[0] = delta[0].saturating_add(x);
            delta[1] = delta[1].saturating_add(y);
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    delta
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_bounds_and_desktop_classes_handle_negative_origins() {
        let screen = Screen {
            x: -1920,
            y: 0,
            size: Size::new(1920, 1080).unwrap(),
            hz: 60,
        };
        assert!(screen.contains(-1920, 0));
        assert!(screen.contains(-1, 1079));
        assert!(!screen.contains(0, 0));
        assert!(!screen.contains(-1921, 500));
        assert!(is_desktop_class("Progman"));
        assert!(is_desktop_class("WorkerW"));
        assert!(!is_desktop_class("Shell_TrayWnd"));
    }
}

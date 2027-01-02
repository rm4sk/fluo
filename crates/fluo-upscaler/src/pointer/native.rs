//! The only module that can acquire the desktop cursor. No system mouse settings are changed.
use super::*;
use crate::Result;
use windows::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint},
    UI::{Input::KeyboardAndMouse::*, Input::*, Magnification::*, WindowsAndMessaging::*},
};

fn drag() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
        .iter()
        .any(|key| {
            // SAFETY: check only whether a mouse button is held during a drag.
            unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
        })
}

pub fn motion(msg: &MSG) -> Point {
    if msg.message != WM_INPUT {
        return [0, 0];
    }
    let mut input = RAWINPUT::default();
    let mut len = std::mem::size_of::<RAWINPUT>() as u32;
    // SAFETY: called before dispatch of the current WM_INPUT message. Pass the real
    // buffer size and only read the union after checking device type and length.
    unsafe {
        let copied = GetRawInputData(
            HRAWINPUT(msg.lParam.0 as _),
            RID_INPUT,
            Some((&raw mut input).cast()),
            &mut len,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        );
        if copied == std::mem::size_of::<RAWINPUT>() as u32
            && input.header.dwType == RIM_TYPEMOUSE.0
        {
            let mouse = input.data.mouse;
            if mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 == 0 {
                return [mouse.lLastX, mouse.lLastY];
            }
        }
    }
    [0, 0]
}

fn listen(window: Option<HWND>) -> Result<()> {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: if window.is_some() {
            RIDEV_INPUTSINK
        } else {
            RIDEV_REMOVE
        },
        hwndTarget: window.unwrap_or_default(),
    };
    // SAFETY: only relative mouse deltas are needed, while the cursor is clipped.
    unsafe {
        RegisterRawInputDevices(&[device], std::mem::size_of_val(&device) as u32)?;
    }
    Ok(())
}

struct Lease {
    old: RECT,
    requested: RECT,
    hidden: bool,
    clipped: bool,
    listening: bool,
}
impl Lease {
    fn take(rect: RECT, popup: HWND) -> Result<Self> {
        let mut old = RECT::default();
        // SAFETY: read and retain the prior clip before changing anything.
        unsafe {
            GetClipCursor(&mut old)?;
            MagInitialize().ok()?;
        }
        let mut lease = Self {
            old,
            requested: rect,
            hidden: false,
            clipped: false,
            listening: false,
        };
        // SAFETY: all successful side effects are recorded immediately, so that
        // returning an error still drops the partially acquired lease.
        unsafe {
            MagShowSystemCursor(false).ok()?;
            lease.hidden = true;
            ClipCursor(Some(&rect))?;
            lease.clipped = true;
        }
        listen(Some(popup))?;
        lease.listening = true;
        Ok(lease)
    }

    fn check(&mut self, rect: RECT) -> Result<()> {
        let mut current = RECT::default();
        // SAFETY: validate on the window thread and update only while actively capturing.
        unsafe {
            GetClipCursor(&mut current)?;
            if current != rect {
                ClipCursor(Some(&rect))?;
            }
            self.requested = rect;
        }
        Ok(())
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if self.listening {
            let _ = listen(None);
        }
        // SAFETY: restore only our own effects. Do not remove a new clip imposed by another app.
        unsafe {
            if self.clipped {
                let mut current = RECT::default();
                if GetClipCursor(&mut current).is_err() || current == self.requested {
                    let _ = ClipCursor(Some(&self.old));
                }
            }
            if self.hidden {
                let _ = MagShowSystemCursor(true);
            }
            let _ = MagUninitialize();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub handle: HCURSOR,
    pub at: [f32; 2],
    pub scale: f32,
}

#[derive(Default)]
pub struct Pointer {
    lease: Option<Lease>,
    policy: Policy,
    edge: Edge,
    geometry: Option<Geometry>,
}

impl Pointer {
    pub fn release(&mut self) {
        *self = Self::default();
    }
    pub fn update(
        &mut self,
        g: Geometry,
        rects: &[Rect],
        motion: Point,
        popup: HWND,
        settings: &fluo_upscale::Settings,
    ) -> Result<Option<Snapshot>> {
        let mut info = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: only the current cursor's handle and position are queried.
        unsafe {
            GetCursorInfo(&mut info)?;
        }
        let p = [info.ptScreenPos.x, info.ptScreenPos.y];
        let pressed = drag();
        if self.geometry != Some(g) {
            self.geometry = Some(g);
            self.edge = Edge::default();
            self.policy.fraction = [0., 0.];
            if self.lease.is_some() {
                self.policy.last = Some(clamp(g.clip(), p));
            }
        }
        if self.lease.is_some()
            && let Some([x, y]) = self.edge.push(g, p, motion, pressed)
        {
            // SAFETY: the target must lie on an actual adjacent display.
            if !unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.is_invalid() {
                self.release();
                self.policy.reenter = true;
                position([x, y])?;
                return Ok(None);
            }
        }
        let point = match self
            .policy
            .step(g, p, pressed, rects, settings.adjust_cursor_speed)
        {
            Action::Free => return Ok(None),
            Action::Give(mapped) => {
                self.lease = None;
                self.edge = Edge::default();
                position(mapped)?;
                return Ok(None);
            }
            Action::Take(q) => {
                self.lease = Some(Lease::take(g.clip(), popup)?);
                q
            }
            Action::Keep(q) => {
                if let Some(lease) = &mut self.lease {
                    lease.check(g.clip())?;
                }
                q
            }
        };
        if point != p {
            position(point)?;
        }
        if !settings.draw_cursor
            || info.flags.0 & CURSOR_SHOWING.0 == 0
            || info.hCursor.is_invalid()
        {
            return Ok(None);
        }
        let [x, y] = g.map(point);
        let [a, b] = g.ratios();
        Ok(Some(Snapshot {
            handle: info.hCursor,
            at: [(x - g.screen.left) as f32, (y - g.screen.top) as f32],
            scale: ((a + b) * 0.5) as f32,
        }))
    }
}

fn position([x, y]: Point) -> Result<()> {
    // SAFETY: callers constrain the point to the source, overlay, or a verified neighbor display.
    unsafe {
        SetCursorPos(x, y)?;
    }
    Ok(())
}

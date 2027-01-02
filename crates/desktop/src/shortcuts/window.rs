//! Client-area capture. No full-desktop fallback: if the target cannot be
//! identified, or is no longer visible, no other window is substituted.
use fluo_core::capture::Frame;
use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, GetWindowDpiAwarenessContext, SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT, SYSTEMTIME},
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC, SRCCOPY, SelectObject,
    },
    Storage::Xps::{PW_CLIENTONLY, PrintWindow},
    System::SystemInformation::GetLocalTime,
    UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetClientRect, GetForegroundWindow, GetWindowLongW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, PW_RENDERFULLCONTENT,
        SW_MINIMIZE, SW_RESTORE, SetForegroundWindow, ShowWindowAsync, WS_EX_TOOLWINDOW,
    },
};

const BAD: &str = "Игровое окно недоступно. Разверните игру и повторите попытку.";
// A worker spawned outside the WebView can inherit virtualized coordinates.
// Match the window's own DPI context for both measurement and rendering.
struct WindowScale(DPI_AWARENESS_CONTEXT);
impl WindowScale {
    fn enter(hwnd: HWND) -> Self {
        // SAFETY: this changes only the calling thread, for the scope of this guard.
        Self(unsafe { SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(hwnd)) })
    }
}
impl Drop for WindowScale {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: this token was returned on the current thread. The guard is !Send.
            unsafe {
                SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Window {
    pub handle: isize,
    pub pid: u32,
}
impl Window {
    fn hwnd(self) -> HWND {
        self.handle as HWND
    }
    pub fn matches(self) -> bool {
        let mut pid = 0;
        // SAFETY: the OS validates the window handle. The out pointer is stack-owned.
        unsafe { GetWindowThreadProcessId(self.hwnd(), &mut pid) != 0 && pid == self.pid }
    }
    pub fn show(self, restore: bool) -> Result<(), &'static str> {
        if !self.matches() {
            return Err(BAD);
        }
        // SAFETY: no borrowed memory is passed. Only the matched game's window is affected.
        unsafe {
            if (!restore || IsZoomed(self.hwnd()) == 0)
                && ShowWindowAsync(self.hwnd(), if restore { SW_RESTORE } else { SW_MINIMIZE }) == 0
            {
                return Err(BAD);
            }
            if restore {
                SetForegroundWindow(self.hwnd());
            }
        }
        Ok(())
    }
    pub(super) fn visible(self) -> bool {
        // SAFETY: these two queries do not retain the handle.
        self.matches() && unsafe { IsWindowVisible(self.hwnd()) != 0 && IsIconic(self.hwnd()) == 0 }
    }
    fn tracked(self, pids: &[u32]) -> bool {
        pids.contains(&self.pid)
            && self.matches()
            && unsafe {
                // SAFETY: read-only queries on the revalidated game HWND.
                IsWindowVisible(self.hwnd()) != 0
                    && GetWindowLongW(self.hwnd(), GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
            }
    }
    fn still_minimized(self, pids: &[u32]) -> bool {
        // SAFETY: IsIconic does not retain the revalidated handle.
        self.tracked(pids) && unsafe { IsIconic(self.hwnd()) != 0 }
    }
    pub fn capture(self) -> Result<Frame, &'static str> {
        let _pixels = WindowScale::enter(self.hwnd());
        if !self.visible() {
            return Err(BAD);
        }
        let (w, h) = size(self.hwnd()).ok_or(BAD)?;
        let frame = print_client(self.hwnd(), w, h)?;
        if !self.visible() || size(self.hwnd()) != Some((w, h)) {
            return Err(BAD);
        }
        Ok(frame)
    }
}

fn size(hwnd: HWND) -> Option<(i32, i32)> {
    let mut rect = RECT::default();
    // SAFETY: rect is writable for the duration of this call.
    if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
        return None;
    }
    let (w, h) = (rect.right, rect.bottom);
    ((1..=12000).contains(&w) && (1..=12000).contains(&h) && w * h <= 32_000_000).then_some((w, h))
}
#[derive(serde::Serialize)]
pub(crate) struct Row {
    pub(super) title: String,
    pub(super) width: i32,
    height: i32,
    pub(super) minimized: bool,
    pid: u32,
}
#[derive(serde::Serialize)]
pub(crate) struct Menu {
    pub(super) revision: u64,
    manual: bool,
    pub(super) selected: Option<usize>,
    pub(super) rows: Vec<Row>,
}

#[derive(Default, Clone)]
pub(super) struct Picker {
    revision: u64,
    choices: std::sync::Arc<[Window]>,
    pinned: Option<Window>,
    minimized: Option<Window>,
}

impl Picker {
    pub fn pinned(&self) -> Option<Window> {
        self.pinned
    }

    pub fn primary_minimized(&self, pids: &[u32]) -> bool {
        self.pinned
            .or(self.minimized)
            .is_some_and(|w| w.still_minimized(pids))
    }

    pub fn target(&self, pids: &[u32]) -> Option<Window> {
        match self.pinned {
            Some(w) => (pids.contains(&w.pid) && w.visible()).then_some(w),
            // Never capture, scale or minimize a helper just because the
            // window we minimized has dropped out of the visible candidates.
            None if self.primary_minimized(pids) => None,
            None => target(pids),
        }
    }

    // An auxiliary game window may stay visible when the main one is minimized.
    // Prefer the one we minimized, unless the user pinned another target.
    pub fn control_target(&self, pids: &[u32]) -> Option<Window> {
        if let Some(w) = self.pinned {
            return w.tracked(pids).then_some(w);
        }
        self.minimized
            .filter(|w| w.still_minimized(pids))
            .or_else(|| search_windows(pids, true))
    }

    pub fn minimize(&mut self, pids: &[u32]) -> Result<(), &'static str> {
        let window = self.target(pids).ok_or("Не удалось найти игровое окно")?;
        window.show(false)?;
        self.minimized = Some(window);
        Ok(())
    }

    pub fn expire(&mut self, pids: &[u32]) -> bool {
        // ShowWindowAsync queues work on the game's thread. A PID sample
        // can arrive before that thread has processed the minimize request.
        self.minimized = self.minimized.filter(|w| w.tracked(pids));
        if self
            .pinned
            .is_some_and(|w| !pids.contains(&w.pid) || !w.matches())
        {
            self.pinned = None;
            self.revision = 0;
            return true;
        }
        false
    }

    pub fn list(&mut self, pids: &[u32]) -> Menu {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut candidates = enumerate(pids);
        candidates.sort_by_key(|(_, row)| std::cmp::Reverse(row.width * row.height));
        self.revision = NEXT.fetch_add(1, Ordering::Relaxed);
        self.choices = candidates.iter().map(|(win, _)| *win).collect();
        Menu {
            revision: self.revision,
            manual: self.pinned.is_some(),
            selected: self.choices.iter().position(|w| Some(*w) == self.pinned),
            rows: candidates.into_iter().map(|(_, row)| row).collect(),
        }
    }

    pub fn choose(
        &mut self,
        pids: &[u32],
        revision: u64,
        index: Option<usize>,
    ) -> Result<bool, &'static str> {
        const STALE: &str = "Список окон изменился. Обновите список.";
        if revision == 0 || self.revision != revision {
            return Err(STALE);
        }
        let next = match index {
            Some(i) => {
                let w = *self.choices.get(i).ok_or(STALE)?;
                if !enumerate(pids).iter().any(|(candidate, _)| *candidate == w) {
                    return Err(STALE);
                }
                Some(w)
            }
            None => None,
        };
        let changed = next != self.pinned;
        if changed {
            self.minimized = None;
        }
        self.revision = 0;
        self.pinned = next;
        Ok(changed)
    }
}

fn enumerate(pids: &[u32]) -> Vec<(Window, Row)> {
    let mut list = Vec::new();
    if !pids.is_empty() {
        let mut search = Search {
            pids,
            best: None,
            area: 0,
            minimized: None,
            list: Some(&mut list),
        };
        // SAFETY: the callback borrows search only for this synchronous call.
        unsafe {
            EnumWindows(Some(inspect), std::ptr::from_mut(&mut search) as isize);
        }
    }
    list
}
struct Search<'a> {
    minimized: Option<&'a mut Vec<Window>>,
    list: Option<&'a mut Vec<(Window, Row)>>,
    pids: &'a [u32],
    best: Option<Window>,
    area: i32,
}
unsafe extern "system" fn inspect(hwnd: HWND, param: isize) -> i32 {
    // SAFETY: EnumWindows runs synchronously on the calling thread, with
    // param pointing to the single, still-live Search value in target() or enumerate().
    let search = unsafe { &mut *(param as *mut Search<'_>) };
    let mut pid = 0;
    // SAFETY: no called Win32 API retains any pointer.
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
        if !search.pids.contains(&pid)
            || IsWindowVisible(hwnd) == 0
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
        {
            return 1;
        }
    }
    // Windows may report an empty client rect for a minimized window.
    // Keep it in the manual list but exclude it from automatic capture.
    // Two entries already mean ambiguity for automatic restore/close.
    // SAFETY: IsIconic does not retain the enumerated handle.
    let minimized = unsafe { IsIconic(hwnd) } != 0;
    if minimized && search.list.is_none() {
        if let Some(windows) = &mut search.minimized
            && windows.len() < 2
        {
            windows.push(Window {
                handle: hwnd as isize,
                pid,
            });
        }
        return 1;
    }
    let (w, h) = if minimized {
        (0, 0)
    } else if let Some(size) = size(hwnd) {
        size
    } else {
        return 1;
    };
    if let Some(list) = &mut search.list {
        let win = Window {
            handle: hwnd as isize,
            pid,
        };
        let mut buf = [0u16; 256];
        // SAFETY: bounded stack buffer. Game windows belong to external
        // processes, so Windows reads the caption without messaging the game.
        let len = unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowTextW(
                hwnd,
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        if win.matches() {
            list.push((
                win,
                Row {
                    title: String::from_utf16_lossy(&buf[..len as usize]),
                    width: w,
                    height: h,
                    minimized,
                    pid,
                },
            ));
        }
        return i32::from(list.len() < 128);
    }
    // SAFETY: the returned HWND is only compared, not owned.
    let active = unsafe { hwnd == GetForegroundWindow() };
    if active || w * h > search.area {
        search.area = w * h;
        search.best = Some(Window {
            handle: hwnd as isize,
            pid,
        });
    }
    i32::from(!active)
}
pub(super) fn target(pids: &[u32]) -> Option<Window> {
    search_windows(pids, false)
}

fn search_windows(pids: &[u32], include_minimized: bool) -> Option<Window> {
    if pids.is_empty() {
        return None;
    }
    let mut minimized = Vec::new();
    let mut search = Search {
        pids,
        minimized: include_minimized.then_some(&mut minimized),
        list: None,
        best: None,
        area: 0,
    };
    // SAFETY: inspect() borrows this stack value only during the synchronous enumeration.
    unsafe {
        EnumWindows(Some(inspect), std::ptr::from_mut(&mut search) as isize);
    }
    search.best.or_else(|| match minimized.as_slice() {
        [window] if window.still_minimized(pids) => Some(*window),
        _ => None,
    })
}

pub(super) fn print_client(hwnd: HWND, w: i32, h: i32) -> Result<Frame, &'static str> {
    if size(hwnd) != Some((w, h)) {
        return Err(BAD);
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    // SAFETY: dimensions are bounded by size(). The top-down 32-bit DIB has
    // exactly w*h*4 bytes. Flush GDI before CPU reads and reselect the old
    // bitmap before deletion. DC handles never leave this thread.
    unsafe {
        let src = GetDC(hwnd);
        if src.is_null() {
            return Err(BAD);
        }
        let dc = CreateCompatibleDC(src);
        if dc.is_null() {
            ReleaseDC(hwnd, src);
            return Err(BAD);
        }
        let bmp = CreateDIBSection(src, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !bmp.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bmp);
            if !old.is_null() && old as isize != -1 {
                let len = (w * h * 4) as usize;
                bits.write_bytes(0, len);
                let mut ok = PrintWindow(hwnd, dc, PW_CLIENTONLY | PW_RENDERFULLCONTENT) != 0;
                GdiFlush();
                let pixels = || std::slice::from_raw_parts(bits.cast::<u8>(), len);
                let blank = |p: &[u8]| p.as_chunks::<4>().0.iter().all(|c| c[..3] == [0, 0, 0]);
                // A redirected surface may exist but still be entirely black
                // before the first paint. Ask the client to render synchronously.
                if !ok || blank(pixels()) {
                    ok = PrintWindow(hwnd, dc, PW_CLIENTONLY) != 0;
                    GdiFlush();
                }
                // Some GDI windows do not have a redirected compositor
                // surface, but can paint their client area into a supplied DC.
                if !ok || blank(pixels()) {
                    use windows_sys::Win32::UI::WindowsAndMessaging::{
                        PRF_CLIENT, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_PRINTCLIENT,
                    };
                    ok = SendMessageTimeoutW(
                        hwnd,
                        WM_PRINTCLIENT,
                        dc as usize,
                        PRF_CLIENT as isize,
                        SMTO_ABORTIFHUNG,
                        350,
                        null_mut(),
                    ) != 0;
                    GdiFlush();
                }
                if (!ok || blank(pixels())) && GetForegroundWindow() == hwnd && IsIconic(hwnd) == 0
                {
                    ok = BitBlt(dc, 0, 0, w, h, src, 0, 0, SRCCOPY) != 0;
                    GdiFlush();
                }
                if ok && !blank(pixels()) {
                    for p in pixels().as_chunks::<4>().0 {
                        rgb.extend_from_slice(&[p[2], p[1], p[0]]);
                    }
                }
                SelectObject(dc, old);
            }
        }
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        DeleteDC(dc);
        ReleaseDC(hwnd, src);
    }
    if rgb.is_empty() {
        return Err("Окно не вернуло изображение. Попробуйте оконный режим.");
    }
    Ok(Frame {
        width: w as u32,
        height: h as u32,
        rgb,
    })
}

pub(super) fn stamp() -> String {
    let mut t = SYSTEMTIME::default();
    // SAFETY: t is valid for this single output.
    unsafe {
        GetLocalTime(&mut t);
    }
    format!(
        "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

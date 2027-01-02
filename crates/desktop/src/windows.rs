//! Windows-specific sampling and process handles. Only process ancestry, the
//! active window owner and an input timestamp are used by the session clock.
pub(crate) mod locale;
mod registry;
mod steam;
#[cfg(test)]
pub(crate) use steam::steam_target;
pub(crate) use steam::{SteamClient, start_steam, steam_client};

use crate::family::Process;
use fluo_core::launch::CommandLine;
use std::{
    io,
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command},
    sync::{Arc, Mutex},
};
use windows_sys::Win32::{
    Foundation::{ERROR_CANCELLED, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Threading::{GetProcessId, WaitForSingleObject},
    },
    UI::{
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId, IsIconic, SW_SHOWNORMAL,
        },
    },
};

pub fn explore_folder(folder: &Path) -> Result<(), String> {
    shell_view("explore", folder.as_os_str())
}

pub fn browse_vndb(url: &str) -> Result<(), String> {
    shell_view("open", url.as_ref())
}

pub const WEBVIEW_PAGE: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";
pub fn open_runtime_page() -> Result<(), String> {
    shell_view("open", WEBVIEW_PAGE.as_ref())
}

pub fn open_releases() -> Result<(), String> {
    shell_view("open", "https://github.com/rm4sk/fluo/releases".as_ref())
}

pub fn open_project() -> Result<(), String> {
    shell_view("open", "https://github.com/rm4sk/fluo".as_ref())
}

pub fn open_steam_library(url: &str) -> Result<(), String> {
    // Let Windows resolve the registered protocol, including portable Steam installs.
    shell_view("open", url.as_ref())
        .map_err(|_| "Не удалось открыть библиотеку Steam. Проверьте установку Steam.".into())
}

// Neither the verb nor the path or URL is supplied by the WebView.
fn shell_view(verb: &str, target: &std::ffi::OsStr) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::SEE_MASK_FLAG_NO_UI;
    let verb: Vec<_> = verb.encode_utf16().chain([0]).collect();
    let file: Vec<_> = target.encode_wide().chain([0]).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: file.as_ptr(),
        lpVerb: verb.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: all string buffers outlive this synchronous call and the caller
    // runs on a blocking worker. Balance COM only when we initialized it.
    unsafe {
        let init = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let err = (ShellExecuteExW(&mut info) == 0).then(io::Error::last_os_error);
        if init >= 0 {
            CoUninitialize();
        }
        if let Some(error) = err {
            return Err(error.to_string());
        }
    }
    Ok(())
}

/// Ask the shell to select one file. This never invokes the file association.
pub fn reveal_image(path: &Path) -> Result<(), String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::Shell::{ILFree, SHOpenFolderAndSelectItems, SHParseDisplayName};
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut item = null_mut();
    // SAFETY: this worker owns the COM initialization until the shell has
    // consumed the absolute PIDL. The UTF-16 path and all out pointers are live.
    unsafe {
        let init = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        if init < 0 {
            return Err("Проводник недоступен. Повторите попытку.".into());
        }
        let parsed = SHParseDisplayName(wide.as_ptr(), null_mut(), &mut item, 0, null_mut());
        let ok =
            parsed >= 0 && !item.is_null() && SHOpenFolderAndSelectItems(item, 0, null(), 0) >= 0;
        if !item.is_null() {
            ILFree(item);
        }
        CoUninitialize();
        if !ok {
            return Err("Не удалось показать файл в Проводнике.".into());
        }
    }
    Ok(())
}

pub fn foreground() -> Option<u32> {
    let mut pid = 0;
    // SAFETY: the OS validates the borrowed handle, and pid is a valid out parameter.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null()
            || IsIconic(window) != 0
            || GetWindowThreadProcessId(window, &mut pid) == 0
        {
            return None;
        }
    }
    Some(pid)
}

pub fn last_input() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: info is initialized with the required structure size.
    (unsafe { GetLastInputInfo(&mut info) } != 0).then_some(info.dwTime)
}

pub fn processes() -> io::Result<Vec<Process>> {
    // SAFETY: TH32CS_SNAPPROCESS does not require an input PID.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE || raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful Toolhelp snapshots are owned CloseHandle resources.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut item = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut rows = Vec::new();
    // SAFETY: the snapshot remains alive and item is a correctly sized buffer.
    if unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut item) } == 0 {
        return Err(io::Error::last_os_error());
    }
    loop {
        let n = item
            .szExeFile
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(item.szExeFile.len());
        rows.push(Process {
            pid: item.th32ProcessID,
            parent: item.th32ParentProcessID,
            name: String::from_utf16_lossy(&item.szExeFile[..n]),
        });
        // SAFETY: the same snapshot and writable buffer are still valid.
        if unsafe { Process32NextW(snapshot.as_raw_handle(), &mut item) } == 0 {
            break;
        }
    }
    Ok(rows)
}

/// Only a child created by this launcher can receive the fallback close action.
/// The original process handle is retained, never reopened by name or PID.
#[derive(Clone)]
pub(crate) struct DirectGame {
    pid: u32,
    child: Arc<Mutex<Child>>,
}
impl DirectGame {
    pub fn new(child: Child) -> Self {
        Self {
            pid: child.id(),
            child: Arc::new(Mutex::new(child)),
        }
    }
    pub fn id(&self) -> u32 {
        self.pid
    }
    pub fn alive(&self) -> io::Result<bool> {
        Ok(self
            .child
            .lock()
            .map_err(|_| io::ErrorKind::Other)?
            .try_wait()?
            .is_none())
    }
    pub fn finish(&self) -> io::Result<()> {
        let mut child = self.child.lock().map_err(|_| io::ErrorKind::Other)?;
        if child.try_wait()?.is_none() {
            child.kill()?;
        }
        Ok(())
    }
}

pub enum Running {
    Direct(DirectGame),
    Handle(OwnedHandle, u32),
}
impl Running {
    // The launcher retains this handle even if a short-lived root has
    // already exited by the time the first process snapshot is collected.
    pub fn started(&self) -> Option<i128> {
        match self {
            Self::Direct(child) => started_at(&*child.child.lock().ok()?),
            Self::Handle(handle, _) => started_at(handle),
        }
    }

    pub fn id(&self) -> u32 {
        match self {
            Self::Direct(c) => c.id(),
            Self::Handle(_, pid) => *pid,
        }
    }
    pub fn alive(&mut self) -> io::Result<bool> {
        match self {
            Self::Direct(child) => child.alive(),
            // SAFETY: a live process handle supports zero-timeout waits.
            Self::Handle(handle, _) => {
                match unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } {
                    WAIT_TIMEOUT => Ok(true),
                    WAIT_OBJECT_0 => Ok(false),
                    _ => Err(io::Error::last_os_error()),
                }
            }
        }
    }
}

pub fn spawn(cmd: &CommandLine, admin: bool) -> Result<Running, String> {
    if !admin {
        let mut command = Command::new(&cmd.tool);
        command.current_dir(&cmd.working_dir);
        // Match ProcessStartInfo.Arguments verbatim. Only a validated .exe is launched.
        if !cmd.args.is_empty() {
            command.raw_arg(&cmd.args);
        }
        return command
            .spawn()
            .map(DirectGame::new)
            .map(Running::Direct)
            .map_err(|e| e.to_string());
    }
    elevate(cmd)
}

fn elevate(cmd: &CommandLine) -> Result<Running, String> {
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<_>>();
    let verb = wide("runas".as_ref());
    let file = wide(cmd.tool.as_os_str());
    let args = wide(cmd.args.as_ref());
    let dir = wide(cmd.working_dir.as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: args.as_ptr(),
        lpDirectory: dir.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: buffers remain allocated until ShellExecuteExW returns on this
    // worker. Only balance a successful COM initialization on this same thread.
    let initialized =
        unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) } >= 0;
    let err = (unsafe { ShellExecuteExW(&mut info) } == 0).then(io::Error::last_os_error);
    if initialized {
        // SAFETY: balanced above, without an await or thread switch.
        unsafe { CoUninitialize() };
    }
    if let Some(e) = err {
        return Err(if e.raw_os_error() == Some(ERROR_CANCELLED as i32) {
            "Запрос прав администратора отменён.".into()
        } else {
            e.to_string()
        });
    }
    if info.hProcess.is_null() {
        return Err("Windows не вернула процесс игры.".into());
    }
    // SAFETY: SEE_MASK_NOCLOSEPROCESS transfers the returned handle to the caller.
    let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess) };
    // SAFETY: the handle remains owned for the duration of this call.
    let pid = unsafe { GetProcessId(process.as_raw_handle()) };
    if pid == 0 {
        return Err(io::Error::last_os_error().to_string());
    }
    Ok(Running::Handle(process, pid))
}

fn query_process(pid: u32, extra: u32) -> Option<OwnedHandle> {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: query or query + wait access only. No inherited handle.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | extra, 0, pid) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: OpenProcess returns an owned CloseHandle resource when non-null.
    Some(unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn image_handle(pid: u32, game: &Path, extra: u32) -> Option<OwnedHandle> {
    use windows_sys::Win32::System::Threading::QueryFullProcessImageNameW;
    let process = query_process(pid, extra)?;
    let mut buffer = vec![0u16; 32768];
    let mut chars = buffer.len() as u32;
    // SAFETY: chars is the capacity in UTF-16 code units, not bytes.
    if unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, buffer.as_mut_ptr(), &mut chars)
    } == 0
    {
        return None;
    }
    let Ok(actual) = String::from_utf16(&buffer[..chars as usize]) else {
        return None;
    };
    let normalize = |s: &str| {
        s.strip_prefix(r"\\?\")
            .unwrap_or(s)
            .replace('/', "\\")
            .to_lowercase()
    };
    game.to_str()
        .is_some_and(|expected| normalize(&actual) == normalize(expected))
        .then_some(process)
}

pub fn same_image(pid: u32, game: &Path) -> bool {
    image_handle(pid, game, 0).is_some()
}

/// Verify path and creation time on the same handle. Retaining it prevents
/// a different process with a recycled PID from becoming the resumed game.
pub fn existing_game(pid: u32, game: &Path) -> Option<(Running, i128)> {
    use windows_sys::Win32::System::Threading::PROCESS_SYNCHRONIZE;
    let handle = image_handle(pid, game, PROCESS_SYNCHRONIZE)?;
    let started = started_at(&handle)?;
    let mut process = Running::Handle(handle, pid);
    process.alive().ok()?.then_some((process, started))
}

pub(crate) fn process_started(pid: u32) -> Option<i128> {
    started_at(&query_process(pid, 0)?)
}

fn started_at(handle: &impl AsRawHandle) -> Option<i128> {
    use windows_sys::Win32::{Foundation::FILETIME, System::Threading::GetProcessTimes};
    let mut created = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: the owned handle has query access and each FILETIME is writable.
    if unsafe {
        GetProcessTimes(
            handle.as_raw_handle(),
            &mut created,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return None;
    }
    const UNIX_EPOCH_TICKS: i128 = 116_444_736_000_000_000;
    let ticks = (i128::from(created.dwHighDateTime) << 32) | i128::from(created.dwLowDateTime);
    Some((ticks - UNIX_EPOCH_TICKS) * 100)
}

/// Called only by the enabled reader during an active session.
pub fn clipboard_sequence() -> u32 {
    // SAFETY: this reads the desktop sequence number and takes no pointers.
    unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

pub fn clipboard_text() -> Option<String> {
    use windows_sys::Win32::System::{
        DataExchange::{
            CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        },
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
    };
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: OpenClipboard is paired with CloseClipboard on this thread.
    // The global block is borrowed only while open, locked before reading
    // and bounded by its size. Never take ownership of Windows data.
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0
            || OpenClipboard(std::ptr::null_mut()) == 0
        {
            return None;
        }
        let result = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                return None;
            }
            let n = GlobalSize(handle) / 2;
            if !(1..=4096).contains(&n) {
                return None;
            }
            let ptr = GlobalLock(handle).cast::<u16>();
            if ptr.is_null() {
                return None;
            }
            let data = std::slice::from_raw_parts(ptr, n);
            let text = data
                .iter()
                .position(|v| *v == 0)
                .and_then(|len| String::from_utf16(&data[..len]).ok());
            GlobalUnlock(handle);
            text
        })();
        CloseClipboard();
        result
    }
}

#[cfg(test)]
mod process_tests {
    use super::*;
    use std::process::Stdio;
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    #[test]
    fn retained_handle_reports_the_start_time_even_after_immediate_exit() {
        let earlier = process_started(std::process::id()).unwrap();
        let path =
            Path::new(&std::env::var_os("SystemRoot").unwrap()).join("System32/hostname.exe");
        let mut child = Command::new(path)
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let start = started_at(&child).unwrap();
        assert!(child.wait().unwrap().success());
        let mut root = Running::Direct(DirectGame::new(child));
        assert_eq!(root.started(), Some(start));
        assert!(start >= earlier);
        assert_eq!(root.id(), pid);
        assert!(!root.alive().unwrap());
    }
}

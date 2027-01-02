//! Stable 1.7.1 owns one Windows mutex for the lifetime of the launcher.
//! Preview instances keep their per-executable Tauri scope and never open that object.
use std::{
    io,
    marker::PhantomData,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
};

const LEGACY_NAME: &str = "Fluo.VNLauncher.SingleInstance";

pub(crate) struct Owner {
    handle: OwnedHandle,
    // A Windows mutex must be released by the same thread that acquired it.
    _same_thread: PhantomData<Rc<()>>,
}
impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: only a successful wait constructs an owner; this handle is still open.
        unsafe {
            ReleaseMutex(self.handle.as_raw_handle());
        }
    }
}

fn reserve(name: &str, wait_ms: u32) -> io::Result<Owner> {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: the name remains NUL-terminated for the call. Default security, no initial ownership.
    let raw = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a successful CreateMutexW returns a new handle that the caller must close.
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    // SAFETY: the local OwnedHandle outlives this finite wait.
    match unsafe { WaitForSingleObject(handle.as_raw_handle(), wait_ms) } {
        WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Owner {
            handle,
            _same_thread: PhantomData,
        }),
        WAIT_TIMEOUT => Err(io::ErrorKind::WouldBlock.into()),
        _ => Err(io::Error::last_os_error()),
    }
}

fn for_channel(prerelease: &str, name: &str, restart: bool) -> io::Result<Option<Owner>> {
    if !prerelease.is_empty() {
        return Ok(None);
    }
    reserve(name, if restart { 20_000 } else { 0 }).map(Some)
}

pub(crate) fn acquire() -> io::Result<Option<Owner>> {
    let restart = std::env::args_os().skip(1).any(|arg| arg == "--restart");
    for_channel(env!("CARGO_PKG_VERSION_PRE"), LEGACY_NAME, restart)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{process::Command, thread};
    fn isolated(case: &str) -> String {
        format!("Fluo.Test.{}.{}", std::process::id(), case)
    }

    #[test]
    fn preview_does_not_observe_or_acquire_the_legacy_mutex() {
        let name = isolated("Preview");
        assert!(for_channel("dev.58", &name, false).unwrap().is_none());
        let other = name.clone();
        let held = reserve(&name, 0).unwrap();
        thread::spawn(move || {
            assert!(for_channel("dev.58", &other, true).unwrap().is_none());
            assert_eq!(
                for_channel("", &other, false).err().unwrap().kind(),
                io::ErrorKind::WouldBlock
            );
        })
        .join()
        .unwrap();
        drop(held);
        assert!(for_channel("", &name, false).unwrap().is_some());
    }

    #[test]
    fn only_a_restart_waits_for_the_previous_owner() {
        let name = isolated("Restart");
        let other = name.clone();
        let held = reserve(&name, 0).unwrap();
        let (ready, wait) = std::sync::mpsc::channel();
        let restart = thread::spawn(move || {
            assert!(reserve(&other, 0).is_err());
            ready.send(()).unwrap();
            assert!(for_channel("", &other, true).unwrap().is_some());
        });
        wait.recv_timeout(std::time::Duration::from_secs(3))
            .unwrap();
        drop(held);
        restart.join().unwrap();
    }

    #[test]
    fn a_managed_launcher_and_rust_agree_on_ownership_without_touching_the_real_name() {
        let name = isolated("Interop");
        let probe = || {
            Command::new("pwsh")
            .args(["-NonInteractive","-NoProfile","-Command",
                "$ErrorActionPreference='Stop'; $m=[Threading.Mutex]::new($false,$env:FLUO_TEST_MUTEX);try{if($m.WaitOne(0)){$m.ReleaseMutex();exit 0};exit 12}finally{$m.Dispose()}"])
            .env("FLUO_TEST_MUTEX",&name).status().unwrap().code()
        };
        let held = reserve(&name, 0).unwrap();
        assert_eq!(probe(), Some(12));
        drop(held);
        assert_eq!(probe(), Some(0));
    }
}

//! Build links in the destination folder and publish them without replacing user files.
use ::windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, IPersistFile,
        },
        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{HSTRING, Interface},
};
use std::path::{Path, PathBuf};

pub(super) fn stem(title: &str, game: i64) -> String {
    let mut name = String::new();
    let mut units = 0;
    for c in title.chars() {
        if c.is_control()
            || r#"<>:"/\|?*"#.contains(c)
            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        {
            continue;
        }
        units += c.len_utf16();
        if units > 96 {
            break;
        }
        name.push(c);
    }
    let name = name.trim_matches([' ', '.']);
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let device = base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|tail| {
            matches!(
                tail,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        });
    if device
        || matches!(
            base.as_str(),
            "" | "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
        )
    {
        format!("Fluo {game}")
    } else {
        name.into()
    }
}

fn with_link<R>(op: impl FnOnce(&IShellLinkW) -> ::windows::core::Result<R>) -> Result<R, String> {
    // SAFETY: this worker owns a balanced COM initialization. The link and its
    // interfaces are only used on this thread and dropped before CoUninitialize.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let result = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .and_then(|link| op(&link));
        CoUninitialize();
        result.map_err(|e| e.to_string())
    }
}

pub(crate) fn save(
    directory: &Path,
    target: &Path,
    icon: &Path,
    title: &str,
    game: i64,
) -> Result<PathBuf, String> {
    let name = stem(title, game);
    let work_dir = target.parent().ok_or("Не найдена папка Fluo")?;
    let mut tmp = tempfile::Builder::new()
        .prefix("Fluo-")
        .suffix(".lnk")
        .tempfile_in(directory)
        .map_err(|e| e.to_string())?
        .into_temp_path();
    let exe = HSTRING::from(target.as_os_str());
    // SAFETY: the strings remain valid during each synchronous COM call.
    // The executable path and the numeric argument are passed separately.
    with_link(|link| unsafe {
        link.SetPath(&exe)?;
        link.SetWorkingDirectory(&HSTRING::from(work_dir.as_os_str()))?;
        link.SetArguments(&HSTRING::from(format!("--play {game}")))?;
        link.SetDescription(&HSTRING::from(format!("{name} — запуск через Fluo")))?;
        link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0)?;
        let persist: IPersistFile = link.cast()?;
        persist.Save(&HSTRING::from(tmp.as_os_str()), true)
    })?;
    if std::fs::metadata(&tmp).map_err(|e| e.to_string())?.len() == 0 {
        return Err("Не удалось записать ярлык".into());
    }
    for n in 1..=999 {
        let path = directory.join(if n == 1 {
            format!("{name}.lnk")
        } else {
            format!("{name} ({n}).lnk")
        });
        match tmp.persist_noclobber(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => tmp = e.path,
            Err(e) => return Err(e.error.to_string()),
        }
    }
    Err("Не найдено свободное имя ярлыка".into())
}

/// Read the stored path only. Resolving a missing target could trigger UI or a network search.
pub(crate) fn target(path: &Path) -> Option<PathBuf> {
    use ::windows::Win32::{System::Com::STGM_READ, UI::Shell::SLGP_RAWPATH};
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    // SAFETY: the link is opened read-only, the buffer is caller-owned and no
    // WIN32_FIND_DATA is requested. No shell command or link argument is run.
    let buf = with_link(|link| unsafe {
        let persist: IPersistFile = link.cast()?;
        persist.Load(&HSTRING::from(path.as_os_str()), STGM_READ)?;
        let mut buf = vec![0u16; 32768];
        link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
        Ok(buf)
    })
    .ok()?;
    let end = buf.iter().position(|v| *v == 0)?;
    (end > 0).then(|| PathBuf::from(OsString::from_wide(&buf[..end])))
}

#[cfg(test)]
pub(super) fn read_properties(path: &Path) -> Result<(String, PathBuf), String> {
    use ::windows::Win32::System::Com::STGM_READ;
    // SAFETY: the test owns this link and provides a writable buffer.
    with_link(|link| unsafe {
        let persist: IPersistFile = link.cast()?;
        persist.Load(&HSTRING::from(path.as_os_str()), STGM_READ)?;
        let mut buf = [0u16; 128];
        link.GetArguments(&mut buf)?;
        let mut icon = [0u16; 512];
        let mut index = -1;
        link.GetIconLocation(&mut icon, &mut index)?;
        assert_eq!(index, 0);
        let field = |buf: &[u16]| {
            String::from_utf16_lossy(&buf[..buf.iter().position(|v| *v == 0).unwrap_or(buf.len())])
        };
        Ok((field(&buf), PathBuf::from(field(&icon))))
    })
}

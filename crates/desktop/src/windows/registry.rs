use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW,
};

pub(super) fn registry_string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let key = wide(subkey);
    let name = wide(value);
    let flags = if root == HKEY_CLASSES_ROOT {
        RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND
    } else {
        RRF_RT_REG_SZ
    };
    let mut buf = vec![0u16; 32768];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: predefined registry handles are borrowed, names are NUL-terminated
    // and the writable buffer size is supplied in bytes.
    let result = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            name.as_ptr(),
            flags,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if result != 0 || size < 4 || size % 2 != 0 {
        return None;
    }
    let value = String::from_utf16(&buf[..(size / 2) as usize]).ok()?;
    let value = value.trim_end_matches('\0');
    (!value.contains('\0')).then(|| value.to_owned())
}

//! Windows CurrentUser DPAPI, byte-compatible with Fluo.Core's VndbTokenStore.
use fluo_core::{Error, Result};
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    },
    core::w,
};
use zeroize::{Zeroize, Zeroizing};
const ENTROPY: &[u8] = b"Fluo.VNDB.Token.v1";
const FAILED: &str =
    "Windows не смогла обработать токен VNDB. Войдите заново в текущей учётной записи Windows.";

struct Buffer(CRYPT_INTEGER_BLOB);
impl Buffer {
    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: DPAPI returned an owned allocation of cbData bytes. The buffer
        // is private and a non-null pointer is checked before every call.
        unsafe { std::slice::from_raw_parts_mut(self.0.pbData, self.0.cbData as usize) }
    }
}
impl Drop for Buffer {
    fn drop(&mut self) {
        if !self.0.pbData.is_null() {
            self.bytes().zeroize();
            // SAFETY: LocalFree is the matching deallocator for both DPAPI calls.
            unsafe {
                LocalFree(self.0.pbData.cast());
            }
        }
    }
}

fn transform(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    if bytes.is_empty() || bytes.len() > 64 * 1024 {
        return Err(Error::Invalid(FAILED));
    }
    let blob = |s: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: s.len() as u32,
        pbData: s.as_ptr().cast_mut(),
    };
    let input = blob(bytes);
    let extra = blob(ENTROPY);
    let mut buffer = Buffer(CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    });
    // SAFETY: input and entropy are read-only for the duration of synchronous
    // calls. Output belongs to Buffer and is freed even on early return.
    let ok = unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                w!("Fluo VNDB token"),
                &extra,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut buffer.0,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &extra,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut buffer.0,
            )
        }
    };
    if ok == 0 || buffer.0.pbData.is_null() || buffer.0.cbData == 0 {
        return Err(Error::Invalid(FAILED));
    }
    Ok(buffer.bytes().to_vec())
}
pub fn protect(bytes: &[u8]) -> Result<Vec<u8>> {
    transform(bytes, true)
}
pub fn unprotect(bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    transform(bytes, false).map(Zeroizing::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_secret_round_trip_and_corruption() {
        let sample = b"fake-test-value-for-vault";
        let mut encrypted = protect(sample).unwrap();
        assert_ne!(encrypted, sample);
        assert_eq!(unprotect(&encrypted).unwrap().as_slice(), sample);
        encrypted.truncate(20);
        assert!(unprotect(&encrypted).is_err());
    }
    #[test]
    #[ignore = "requires Windows, full Git history, .NET 8 SDK, PowerShell and NuGet"]
    fn upstream_171_token_exchange() {
        use std::{fs, path::Path, process::Command};
        let d = tempfile::tempdir().unwrap();
        let lab = d.path();
        let run = |cmd: &mut Command| assert!(cmd.status().unwrap().success());
        let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        run(Command::new("git")
            .current_dir(crate_dir.join("../.."))
            .args(["archive", "--format=tar", "-o"])
            .arg(lab.join("reference.tar"))
            .args(["f40e63f1088e4672ebfbbc91ef19857812dc670e", "Fluo.Core"]));
        run(Command::new("tar.exe")
            .current_dir(lab)
            .args(["-xf", "reference.tar"]));
        run(Command::new("dotnet").current_dir(lab).args([
            "publish",
            "Fluo.Core/Fluo.Core.csproj",
            "-c",
            "Release",
            "-o",
            "reference",
            "--nologo",
        ]));
        fs::write(
            lab.join("from-rust.dat"),
            protect(b"offline-fixture-rust").unwrap(),
        )
        .unwrap();
        fluo_core::steamgrid::store(lab, Some(&protect(b"offline-grid-rust").unwrap())).unwrap();
        run(Command::new("pwsh")
            .current_dir(lab)
            .args(["-NoProfile", "-NonInteractive", "-File"])
            .arg(crate_dir.join("tests/vault.ps1")));
        let sample = fs::read(lab.join("from-dotnet.dat")).unwrap();
        assert!(unprotect(&sample).unwrap().as_slice() == b"offline-fixture-dotnet");
        let grid = fluo_core::steamgrid::load(lab).unwrap();
        assert_eq!(unprotect(&grid).unwrap().as_slice(), b"offline-grid-dotnet");
    }
}

//! Build a local delta from two trusted Rust ZIPs. Never open a live profile.
//! Both input digests must come from the builder via a trusted channel.
use fluo_core::{
    launch::local_directory,
    updates::portable::{self, Stage},
};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn package(path: &Path, digest: &str, scratch: &Path) -> Result<Stage> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Expected a SHA-256 digest".into());
    }
    let mut sha = [0; 32];
    for (i, b) in sha.iter_mut().enumerate() {
        *b = u8::from_str_radix(&digest[2 * i..2 * i + 2], 16)?;
    }
    let file = File::open(path)?;
    let size = file.metadata()?.len();
    Ok(portable::prepare(file, size, sha, scratch)?)
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [old, before, new, after, output] = args.as_slice() else {
        return Err("Expected old.zip SHA256 new.zip SHA256 output.fluoupdate".into());
    };
    let output = std::env::current_dir()?.join(PathBuf::from(output));
    let parent = output.parent().ok_or("Missing destination folder")?;
    local_directory(parent)?;
    if output.extension().is_none_or(|e| e != "fluoupdate")
        || output
            .file_name()
            .is_none_or(|n| n.to_string_lossy().contains(':'))
        || output.try_exists()?
    {
        return Err("Choose a new .fluoupdate file".into());
    }
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let base = package(old.as_ref(), before.to_str().ok_or("Bad digest")?, root)?;
    let next = package(new.as_ref(), after.to_str().ok_or("Bad digest")?, root)?;
    let mut patch = tempfile::NamedTempFile::new_in(parent)?;
    let count = base.write_delta(&next, patch.as_file_mut())?;
    patch.as_file().sync_all()?;
    let mut input = patch.reopen()?;
    let mut hash = Sha256::new();
    let size = input.metadata()?.len();
    let mut buffer = [0; 32 * 1024];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    let digest: [u8; 32] = hash.finalize().into();
    input.rewind()?;
    let rebuilt = base.prepare_delta(input, size, digest, root)?;
    next.verify(rebuilt.path())?;

    // Use two verified views of the base to test an in-place switch and
    // verify every restored file independently after rollback.
    let app = package(old.as_ref(), before.to_str().ok_or("Bad digest")?, root)?;
    fs::write(app.path().join("portable.txt"), b"")?;
    fs::create_dir(app.path().join("Data"))?;
    let data = app.path().join("Data/fixture.txt");
    fs::write(&data, b"before")?;
    let previous = portable::Original::from(base);
    previous.switch(app.path(), &rebuilt, portable::Target::Update)?;
    next.verify(app.path())?;
    if fs::read(&data)? != b"before" {
        return Err("Data changed".into());
    }
    fs::write(&data, b"after")?;
    previous.switch(app.path(), &rebuilt, portable::Target::Original)?;
    app.verify(app.path())?;
    if fs::read(&data)? != b"after" {
        return Err("Data changed during rollback".into());
    }
    patch.persist_noclobber(&output).map_err(|e| e.error)?;
    println!("Verified {count} changed files, {size} bytes. Update and rollback passed.");
    print!("SHA256 ");
    for byte in digest {
        print!("{byte:02X}");
    }
    println!();
    Ok(())
}

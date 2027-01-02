//! Optional private cache for the embedded sources. Any read, validation or write
//! failure is recoverable: the helper can always recompile the original HLSL.
use super::{Result, bytes, compile, s};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
const MAX_BYTES: u64 = 4 * 1024 * 1024;

pub fn configure(dir: &Path) {
    if dir.is_absolute() && std::fs::create_dir_all(dir).is_ok() {
        let _ = DIRECTORY.set(dir.to_owned());
    }
}

struct Key([u8; 32]);
impl Key {
    fn new(source: &str, entry: &str, profile: &str) -> Self {
        Self(
            Sha256::new()
                .chain_update(b"fluo-v1-dxbc-opt3\0")
                .chain_update(profile)
                .chain_update([0])
                .chain_update(entry)
                .chain_update([0])
                .chain_update(source)
                .finalize()
                .into(),
        )
    }
    fn path(&self, dir: &Path) -> PathBuf {
        let name = self
            .0
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        dir.join(format!("{name}.cso"))
    }
    fn digest(&self, code: &[u8]) -> [u8; 32] {
        Sha256::new()
            .chain_update(self.0)
            .chain_update(code)
            .finalize()
            .into()
    }
    fn read(&self, dir: &Path) -> Option<Vec<u8>> {
        let file = std::fs::File::open(self.path(dir)).ok()?;
        let mut contents = vec![];
        file.take(MAX_BYTES + 1).read_to_end(&mut contents).ok()?;
        if contents.len() as u64 > MAX_BYTES || contents.len() < 36 {
            return None;
        }
        let (tag, code) = contents.split_at(32);
        if !code.starts_with(b"DXBC") || self.digest(code) != tag {
            return None;
        }
        Some(code.to_vec())
    }
    fn write(&self, dir: &Path, code: &[u8]) -> io::Result<()> {
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&self.digest(code))?;
        temp.write_all(code)?;
        temp.persist(self.path(dir))?;
        Ok(())
    }
}

pub(super) fn create<T>(
    source: &str,
    entry: &str,
    label: &str,
    vertex: bool,
    build: impl Fn(&[u8]) -> Result<T>,
) -> Result<T> {
    let profile = if vertex { "vs_5_0" } else { "ps_5_0" };
    let cache = DIRECTORY
        .get()
        .map(|dir| (dir, Key::new(source, entry, profile)));
    if let Some((dir, key)) = &cache
        && let Some(code) = key.read(dir)
        && let Ok(shader) = build(&code)
    {
        return Ok(shader);
    }
    let compiled = compile(
        source,
        entry,
        if vertex { s!("vs_5_0") } else { s!("ps_5_0") },
        label,
    )?;
    let shader = build(bytes(&compiled))?;
    if let Some((dir, key)) = cache {
        let _ = key.write(dir, bytes(&compiled));
    }
    Ok(shader)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disambiguates_source_and_entry_points_and_rejects_broken_cache() {
        let dir = tempfile::tempdir().unwrap();
        let k = Key::new("source", "one", "ps_5_0");
        let p = k.path(dir.path());
        assert_ne!(p, Key::new("source", "two", "ps_5_0").path(dir.path()));
        assert_ne!(p, Key::new("source", "one", "vs_5_0").path(dir.path()));
        k.write(dir.path(), b"DXBCtest-bytecode").unwrap();
        assert_eq!(k.read(dir.path()).unwrap(), b"DXBCtest-bytecode");
        assert!(
            Key::new("other", "one", "ps_5_0")
                .read(dir.path())
                .is_none()
        );
        let mut damaged = std::fs::read(&p).unwrap();
        *damaged.last_mut().unwrap() ^= 1;
        std::fs::write(&p, &damaged).unwrap();
        assert!(k.read(dir.path()).is_none());
        std::fs::write(&p, b"DX").unwrap();
        assert!(k.read(dir.path()).is_none());
    }
}

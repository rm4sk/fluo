//! File-level deltas between two already verified Rust packages. The ZIP
//! comment binds both complete file sets. A digest from a trusted source is
//! still required before opening any externally supplied delta.
use super::*;
use zip::{ZipWriter, write::SimpleFileOptions};

impl Stage {
    fn identity(&self) -> String {
        let mut hash = Sha256::new();
        for (name, fp) in FILES.iter().zip(&self.files) {
            hash.update(name.as_bytes());
            hash.update([0]);
            hash.update(fp.size.to_le_bytes());
            hash.update(fp.hash);
        }
        use std::fmt::Write as _;
        let mut id = String::with_capacity(64);
        for byte in hash.finalize() {
            write!(id, "{byte:02x}").expect("writing to a string");
        }
        id
    }

    /// The caller supplies an empty seekable writer. Publish its contents only
    /// after a successful return and a round trip against the full package.
    pub fn write_delta(&self, next: &Self, mut output: impl Write + Seek) -> Result<usize> {
        let count = self
            .files
            .iter()
            .zip(&next.files)
            .filter(|(a, b)| a != b)
            .count();
        if count == 0 || count == FILES.len() || output.seek(io::SeekFrom::End(0))? != 0 {
            return Err(BAD_PACKAGE);
        }
        self.verify(self.path())?;
        next.verify(next.path())?;
        let mut zip = ZipWriter::new(output);
        zip.set_comment(format!(
            "Fluo-Rust-1:{}:{}",
            self.identity(),
            next.identity()
        ))?;
        for (i, name) in FILES.into_iter().enumerate() {
            let fp = next.files[i];
            if self.files[i] == fp {
                continue;
            }
            let options = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .last_modified_time(zip::DateTime::default());
            if let Some(data) = blocks::diff(self, next, i)? {
                zip.start_file(format!("{name}.blocks"), options)?;
                zip.write_all(&data)?;
            } else {
                zip.start_file(name, options)?;
                if copy_exact(File::open(next.path().join(name))?, &mut zip, fp.size)? != fp.hash {
                    return Err(MISMATCH);
                }
            }
        }
        if zip.finish()?.stream_position()? > MAX_PACKAGE {
            return Err(BAD_PACKAGE);
        }
        Ok(count)
    }

    /// Materialize a complete stage in scratch. No live application files
    /// participate in reconstruction, including after an interrupted switch.
    pub fn prepare_delta(
        &self,
        source: impl Read,
        size: u64,
        expected: [u8; 32],
        scratch: &Path,
    ) -> Result<Self> {
        let zip = verified_zip(source, size, expected, scratch)?;
        let prefix = format!("Fluo-Rust-1:{}:", self.identity());
        let target = zip
            .comment()
            .strip_prefix(prefix.as_bytes())
            .ok_or(MISMATCH)?;
        let target: [u8; 64] = target.try_into().map_err(|_| MISMATCH)?;
        if zip.is_empty() || zip.len() >= FILES.len() {
            return Err(BAD_PACKAGE);
        }
        self.verify(self.path())?;
        let rebuilt = extract(zip, scratch, Some(self), "")?;
        if rebuilt.identity().as_bytes() != target {
            return Err(MISMATCH);
        }
        Ok(rebuilt)
    }
}

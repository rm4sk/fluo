//! Optional compact representation for a single file. Integers are u32 LE.
//! Each command copies bytes from the verified old file or contains literal
//! bytes. It cannot reference the output, another file or a filesystem path.
use super::*;
use std::collections::HashMap;

pub(super) const CAP: usize = 64 * 1024 * 1024;
const MATCH: usize = 32;
const LITERAL: u32 = u32::MAX;

fn command(buf: &mut Vec<u8>, offset: u32, length: usize) {
    buf.extend(offset.to_le_bytes());
    buf.extend((length as u32).to_le_bytes());
}

fn literal(buf: &mut Vec<u8>, bytes: &[u8]) {
    if !bytes.is_empty() {
        command(buf, LITERAL, bytes.len());
        buf.extend(bytes);
    }
}

fn encode(old: &[u8], new: &[u8]) -> Option<Vec<u8>> {
    if old.len().max(new.len()) > CAP || old.len().min(new.len()) < MATCH {
        return None;
    }
    // Retain one offset per sampled string. The choice never depends on map order.
    let mut index = HashMap::new();
    for start in (0..=old.len() - MATCH).step_by(64) {
        index.entry(&old[start..start + MATCH]).or_insert(start);
    }
    let mut data = (new.len() as u32).to_le_bytes().to_vec();
    let mut pos = 0;
    let mut pending = 0;
    while pos + MATCH <= new.len() {
        let Some(&offset) = index.get(&new[pos..pos + MATCH]) else {
            pos += 1;
            continue;
        };
        let mut start = offset;
        while pos > pending && start > 0 && new[pos - 1] == old[start - 1] {
            pos -= 1;
            start -= 1;
        }
        let mut len = offset - start + MATCH;
        while pos + len < new.len() && start + len < old.len() && new[pos + len] == old[start + len]
        {
            len += 1;
        }
        literal(&mut data, &new[pending..pos]);
        command(&mut data, start as u32, len);
        pos += len;
        pending = pos;
    }
    literal(&mut data, &new[pending..]);
    (data.len() < new.len() * 3 / 4).then_some(data)
}

fn number(bytes: &mut &[u8]) -> Result<u32> {
    let mut raw = [0; 4];
    bytes.read_exact(&mut raw)?;
    Ok(u32::from_le_bytes(raw))
}

fn decode(old: &[u8], mut data: &[u8], limit: usize) -> Result<Vec<u8>> {
    let size = number(&mut data)? as usize;
    if !(1..=CAP.min(limit)).contains(&size) || data.len() > CAP {
        return Err(BAD_PACKAGE);
    }
    let mut result = Vec::with_capacity(size);
    while result.len() < size {
        let offset = number(&mut data)?;
        let len = number(&mut data)? as usize;
        if len == 0 || len > size - result.len() {
            return Err(BAD_PACKAGE);
        }
        if offset == LITERAL {
            let (literal, rest) = data.split_at_checked(len).ok_or(BAD_PACKAGE)?;
            result.extend(literal);
            data = rest;
        } else {
            let tail = old.get(offset as usize..).ok_or(BAD_PACKAGE)?;
            if len < MATCH {
                return Err(BAD_PACKAGE);
            }
            result.extend(tail.get(..len).ok_or(BAD_PACKAGE)?);
        }
    }
    if !data.is_empty() {
        return Err(BAD_PACKAGE);
    }
    Ok(result)
}

fn bytes(stage: &Stage, i: usize) -> Result<Vec<u8>> {
    let fp = stage.files[i];
    if fp.size > CAP as u64 {
        return Err(BAD_PACKAGE);
    }
    let mut data = Vec::with_capacity(fp.size as usize);
    if copy_exact(File::open(stage.path().join(FILES[i]))?, &mut data, fp.size)? != fp.hash {
        return Err(MISMATCH);
    }
    Ok(data)
}

pub(super) fn diff(old: &Stage, new: &Stage, i: usize) -> Result<Option<Vec<u8>>> {
    if old.files[i].size.max(new.files[i].size) > CAP as u64 {
        return Ok(None);
    }
    Ok(encode(&bytes(old, i)?, &bytes(new, i)?))
}

pub(super) fn rebuild(
    old: &Stage,
    i: usize,
    entry: impl Read,
    size: u64,
    remaining: u64,
    out: &mut File,
) -> Result<Fingerprint> {
    if size > CAP as u64 {
        return Err(BAD_PACKAGE);
    }
    let mut data = Vec::with_capacity(size as usize);
    copy_exact(entry, &mut data, size)?;
    let rebuilt = decode(&bytes(old, i)?, &data, remaining as usize)?;
    out.write_all(&rebuilt)?;
    Ok(Fingerprint {
        size: rebuilt.len() as u64,
        hash: Sha256::digest(&rebuilt).into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_shifted_data_and_handles_both_file_sizes() {
        let old: Vec<u8> = (0..4096_u32).flat_map(u32::to_le_bytes).collect();
        let larger = [b"new header".as_slice(), &old, b"footer"].concat();
        for (from, to) in [(&old, &larger), (&larger, &old)] {
            let patch = encode(from, to).unwrap();
            assert!(patch.len() < to.len() / 10);
            assert_eq!(decode(from, &patch, to.len()).unwrap(), *to);
            assert!(decode(from, &patch, to.len() - 1).is_err());
            for n in 0..patch.len() {
                assert!(decode(from, &patch[..n], to.len()).is_err());
            }
        }
        assert!(encode(&old, &vec![7; 4096]).is_none());
    }

    #[test]
    fn no_overflow_empty_commands_forward_references_or_trailing_bytes() {
        let old = [0; 128];
        for words in [
            [32, 0, 0],
            [32, 127, 32],
            [32, 0, 33],
            [32, u32::MAX, 32],
            [32, u32::MAX - 1, 32],
            [0, 0, 0],
            [u32::MAX, 1, 1],
        ] {
            let data: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
            assert!(decode(&old, &data, CAP).is_err());
        }
        let mut data = encode(&[8; 1024], &[8; 1024]).unwrap();
        data.push(0);
        assert!(decode(&[8; 1024], &data, CAP).is_err());
    }
}

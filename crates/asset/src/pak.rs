use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs,
    io::{self, ErrorKind, Write},
    ops::Range,
    path::{Path, PathBuf},
};

use crate::AssetGuid;

const MAGIC: &[u8; 4] = b"RPAK";
const VERSION: u32 = 1;

/// Write runtime payloads in GUID order, publishing the completed archive atomically.
pub fn write_pak(path: &Path, entries: &BTreeMap<AssetGuid, Vec<u8>>) -> io::Result<()> {
    atomic_write(path, |staged| {
        staged.write_all(MAGIC)?;
        staged.write_all(&VERSION.to_le_bytes())?;
        let count = u32::try_from(entries.len()).map_err(io::Error::other)?;
        staged.write_all(&count.to_le_bytes())?;
        for (guid, data) in entries {
            staged.write_all(guid.as_bytes())?;
            staged.write_all(&(data.len() as u64).to_le_bytes())?;
            staged.write_all(data)?;
        }
        Ok(())
    })
}

fn atomic_write(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    write(staged.as_file_mut())?;
    staged.persist(path)?;
    Ok(())
}

/// A mounted archive. Returned slices borrow the original runtime payloads.
pub struct Pak {
    source: PathBuf,
    bytes: Cow<'static, [u8]>,
    entries: BTreeMap<AssetGuid, Range<usize>>,
}

impl Pak {
    pub fn open(path: &Path) -> io::Result<Self> {
        let bytes = fs::read(path)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
        Self::mount(path, bytes)
    }

    pub fn mount(source: &Path, bytes: impl Into<Cow<'static, [u8]>>) -> io::Result<Self> {
        let bytes = bytes.into();
        let entries = index(&bytes).map_err(|e| {
            io::Error::new(ErrorKind::InvalidData, format!("{}: {e}", source.display()))
        })?;
        Ok(Self {
            source: source.into(),
            bytes,
            entries,
        })
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        atomic_write(path, |file| file.write_all(&self.bytes))
    }

    pub fn get(&self, guid: AssetGuid) -> io::Result<&[u8]> {
        self.entries
            .get(&guid)
            .map(|range| &self.bytes[range.clone()])
            .ok_or_else(|| {
                io::Error::new(
                    ErrorKind::NotFound,
                    format!("{}: missing asset {guid}", self.source.display()),
                )
            })
    }
}

fn take<const N: usize>(rest: &mut &[u8]) -> io::Result<[u8; N]> {
    let (field, tail) = rest
        .split_first_chunk()
        .ok_or_else(|| io::Error::other("truncated archive"))?;
    *rest = tail;
    Ok(*field)
}

fn index(bytes: &[u8]) -> io::Result<BTreeMap<AssetGuid, Range<usize>>> {
    let mut rest = bytes;
    let truncated = || io::Error::other("truncated archive");
    if rest.split_off(..4).ok_or_else(truncated)? != MAGIC {
        return Err(io::Error::other("invalid archive signature"));
    }
    let version = u32::from_le_bytes(take(&mut rest)?);
    if version != VERSION {
        return Err(io::Error::other(format!(
            "unsupported archive version {version}"
        )));
    }
    let count = u32::from_le_bytes(take(&mut rest)?);
    let mut entries = BTreeMap::new();
    for _ in 0..count {
        let guid = AssetGuid::from_bytes(take(&mut rest)?);
        let length = u64::from_le_bytes(take(&mut rest)?);
        let length = usize::try_from(length).map_err(io::Error::other)?;
        let start = bytes.len() - rest.len();
        rest.split_off(..length).ok_or_else(truncated)?;
        if entries.insert(guid, start..start + length).is_some() {
            return Err(io::Error::other(format!("duplicate asset {guid}")));
        }
    }
    if !rest.is_empty() {
        return Err(io::Error::other("unexpected trailing archive data"));
    }
    Ok(entries)
}

//! Shared bounded ZIP index for the metadata/image reader and standalone media
//! player. The ZIP crate still decodes every payload; this preflight prevents
//! the library's index from silently collapsing duplicate raw names or growing
//! from an unchecked footer. Neither caller extracts archive paths to disk.
use percent_encoding::{percent_decode, percent_decode_str};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    io::{self, Read, Seek, SeekFrom},
    rc::Rc,
};
use zip::{
    ZipArchive,
    read::{ArchiveOffset, Config, ZipFile},
};

const MAX_ENTRIES: usize = 4096;
const MAX_DIRECTORY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ZIP64_EXTENSION_BYTES: u64 = 64 * 1024;
const MAX_PATH_BYTES: usize = 4096;
const EOCD: &[u8; 4] = b"PK\x05\x06";
const ZIP64_LOCATOR: &[u8; 4] = b"PK\x06\x07";
const ZIP64_END: &[u8; 4] = b"PK\x06\x06";
const CENTRAL_FILE: &[u8; 4] = b"PK\x01\x02";

pub(crate) struct Entry {
    pub name: String,
    pub is_dir: bool,
}

struct Directory {
    start: u64,
    count: usize,
    bytes: Vec<u8>,
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap())
}
fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}
fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}
fn read_at(reader: &mut (impl Read + Seek), at: u64, bytes: &mut [u8]) -> Result<(), String> {
    reader
        .seek(SeekFrom::Start(at))
        .and_then(|_| reader.read_exact(bytes))
        .map_err(|e| format!("read SIQ ZIP directory: {e}"))
}

fn preflight(reader: &mut (impl Read + Seek)) -> Result<Directory, String> {
    let size = reader
        .seek(SeekFrom::End(0))
        .map_err(|e| format!("read SIQ ZIP size: {e}"))?;
    // ZIP comments are at most 65535 bytes. Require the footer at EOF, rather
    // than searching arbitrarily far through the input for a plausible footer.
    let mut tail = vec![0; size.min(22 + u64::from(u16::MAX)) as usize];
    let tail_start = size - tail.len() as u64;
    read_at(reader, tail_start, &mut tail)?;
    let end_at = tail
        .windows(4)
        .enumerate()
        .rfind(|(i, sig)| {
            *sig == EOCD
                && i + 22 <= tail.len()
                && i + 22 + usize::from(u16_at(&tail, i + 20)) == tail.len()
        })
        .map(|(i, _)| i)
        .ok_or("invalid SIQ ZIP: missing complete end-of-directory footer")?;
    let footer_at = tail_start + end_at as u64;
    let footer = &tail[end_at..];
    if u16_at(footer, 4) != 0 || u16_at(footer, 6) != 0 || u16_at(footer, 8) != u16_at(footer, 10) {
        return Err("multi-disk SIQ ZIP is not supported".into());
    }
    let count32 = u16_at(footer, 10);
    let bytes32 = u32_at(footer, 12);
    let start32 = u32_at(footer, 16);
    // The pinned zip reader recognizes ZIP64 through the count/offset marker.
    // The length marker alone is impossible for our bounded central directory.
    let (count, directory_len, directory_start, directory_end) = if count32 == u16::MAX
        || start32 == u32::MAX
    {
        let locator_at = footer_at
            .checked_sub(20)
            .ok_or("invalid SIQ ZIP64 locator")?;
        let mut locator = [0; 20];
        read_at(reader, locator_at, &mut locator)?;
        if &locator[..4] != ZIP64_LOCATOR || u32_at(&locator, 4) != 0 || u32_at(&locator, 16) != 1 {
            return Err("invalid or multi-disk SIQ ZIP64 locator".into());
        }
        let zip64_at = u64_at(&locator, 8);
        let record_len = locator_at
            .checked_sub(zip64_at)
            .ok_or("invalid SIQ ZIP64 record offset")?;
        if !(56..=56 + MAX_ZIP64_EXTENSION_BYTES).contains(&record_len) {
            return Err("invalid or oversized SIQ ZIP64 footer".into());
        }
        let mut footer64 = [0; 56];
        read_at(reader, zip64_at, &mut footer64)?;
        if &footer64[..4] != ZIP64_END
            || u64_at(&footer64, 4) != record_len - 12
            || u32_at(&footer64, 16) != 0
            || u32_at(&footer64, 20) != 0
            || u64_at(&footer64, 24) != u64_at(&footer64, 32)
        {
            return Err("invalid or multi-disk SIQ ZIP64 footer".into());
        }
        let count = u64_at(&footer64, 32);
        let length = u64_at(&footer64, 40);
        let start = u64_at(&footer64, 48);
        if (count32 != u16::MAX && u64::from(count32) != count)
            || (bytes32 != u32::MAX && u64::from(bytes32) != length)
            || (start32 != u32::MAX && u64::from(start32) != start)
        {
            return Err("inconsistent SIQ ZIP64 and ZIP32 footers".into());
        }
        (count, length, start, zip64_at)
    } else {
        (
            u64::from(count32),
            u64::from(bytes32),
            u64::from(start32),
            footer_at,
        )
    };
    if count > MAX_ENTRIES as u64 {
        return Err("too many entries in SIQ archive (max 4096)".into());
    }
    if count != 0 {
        let mut start = [0; 4];
        read_at(reader, 0, &mut start)?;
        if &start != b"PK\x03\x04" {
            return Err("prefixed/self-extracting SIQ ZIP is not supported".into());
        }
    }
    if directory_len > MAX_DIRECTORY_BYTES
        || directory_len < count * 46
        || directory_start.checked_add(directory_len) != Some(directory_end)
    {
        return Err("invalid or oversized SIQ ZIP central directory (max 16 MiB)".into());
    }
    let mut metadata = vec![0; (size - directory_start) as usize];
    read_at(reader, directory_start, &mut metadata)?;
    // Refuse ambiguous alternate footer signatures inside this bounded index;
    // the zip decoder searches backwards for signatures even in comments.
    if metadata
        .windows(4)
        .enumerate()
        .any(|(i, sig)| sig == EOCD && directory_start + i as u64 != footer_at)
    {
        return Err("ambiguous SIQ ZIP end-of-directory footer".into());
    }
    if directory_start + metadata.len() as u64 != size {
        return Err("invalid SIQ ZIP directory size".into());
    }
    // Count physical directory entries, not the library's name-index size.
    // Reject truncated/extra records and invalid UTF-8 flagged as UTF-8.
    let count = count as usize;
    let directory = &metadata[..directory_len as usize];
    let mut at = 0;
    let mut raw_names = HashSet::with_capacity(count);
    for _ in 0..count {
        let header = directory
            .get(at..at + 46)
            .ok_or("truncated SIQ ZIP directory entry")?;
        if &header[..4] != CENTRAL_FILE || u16_at(header, 34) != 0 {
            return Err("invalid or multi-disk SIQ ZIP directory entry".into());
        }
        let name_len = usize::from(u16_at(header, 28));
        let extra_len = usize::from(u16_at(header, 30));
        let comment_len = usize::from(u16_at(header, 32));
        if name_len == 0 || name_len > MAX_PATH_BYTES {
            return Err("invalid or oversized SIQ ZIP filename".into());
        }
        let name = directory
            .get(at + 46..at + 46 + name_len)
            .ok_or("truncated SIQ ZIP filename")?;
        if u16_at(header, 8) & (1 << 11) != 0 && std::str::from_utf8(name).is_err() {
            return Err("invalid UTF-8 SIQ ZIP filename".into());
        }
        if !raw_names.insert(name) {
            return Err("duplicate ZIP path (raw central directory name)".into());
        }
        // ZIP Unicode path extra fields can override the decoded name in the
        // library. Check the original bytes too, independently of that alias.
        let raw = name.strip_suffix(b"/").unwrap_or(name);
        let decoded: Vec<_> = percent_decode(raw).collect();
        if !safe_path_bytes(raw) || !safe_path_bytes(&decoded) {
            return Err("unsafe ZIP path (raw central directory name)".into());
        }
        at += 46 + name_len + extra_len + comment_len;
        if at > directory.len() {
            return Err("truncated SIQ ZIP directory entry fields".into());
        }
    }
    if at != directory.len() {
        return Err("SIQ ZIP directory entry count mismatch".into());
    }
    Ok(Directory {
        start: directory_start,
        count,
        bytes: metadata,
    })
}

// During index construction the ZIP crate sees only the validated metadata
// snapshot. If it rejects a header it cannot fall back to forged footers in
// compressed payloads. Normal payload reads are enabled only after validation.
struct IndexedReader<R> {
    inner: R,
    indexing: Rc<Cell<bool>>,
    dir: Directory,
}
impl<R: Seek> Seek for IndexedReader<R> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}
impl<R: Read + Seek> Read for IndexedReader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if !self.indexing.get() {
            return self.inner.read(out);
        }
        let pos = self.inner.stream_position()?;
        let end = self.dir.start + self.dir.bytes.len() as u64;
        if pos >= end || out.is_empty() {
            return Ok(0);
        }
        // ZIP scans a small window backwards across the directory boundary.
        // Mask that prefix, and terminate if it asks for an earlier window.
        let n = (out.len() as u64).min(end - pos) as usize;
        let zeros = self.dir.start.saturating_sub(pos).min(n as u64) as usize;
        if zeros == n {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "ZIP index outside validated directory",
            ));
        }
        out[..zeros].fill(0);
        let start = pos.max(self.dir.start) - self.dir.start;
        out[zeros..n].copy_from_slice(&self.dir.bytes[start as usize..start as usize + n - zeros]);
        self.inner.seek(SeekFrom::Start(pos + n as u64))?;
        Ok(n)
    }
}

pub(crate) fn open(
    mut reader: impl Read + Seek,
) -> Result<(ZipArchive<impl Read + Seek>, Vec<Entry>), String> {
    let dir = preflight(&mut reader)?;
    let expected_count = dir.count;
    let expected_start = dir.start;
    let indexing = Rc::new(Cell::new(true));
    let mut archive = ZipArchive::with_config(
        Config {
            archive_offset: ArchiveOffset::Known(0),
        },
        IndexedReader {
            inner: reader,
            indexing: indexing.clone(),
            dir,
        },
    )
    .map_err(|e| format!("invalid SIQ ZIP: {e}"))?;
    if archive.len() != expected_count {
        return Err("duplicate ZIP path or directory entry count mismatch".into());
    }
    if archive.offset() != 0 || archive.central_directory_start() != expected_start {
        return Err("SIQ ZIP directory offset mismatch".into());
    }
    indexing.set(false);
    let mut seen = HashMap::new();
    let mut entries = Vec::with_capacity(expected_count);
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|e| format!("ZIP entry: {e}"))?;
        let entry = canonical_entry(&file)?;
        if seen.insert(entry.name.clone(), entry.is_dir).is_some() {
            return Err(format!("duplicate ZIP path: {}", entry.name));
        }
        entries.push(entry);
    }
    for entry in &entries {
        for (i, _) in entry.name.match_indices('/') {
            if seen.get(&entry.name[..i]) == Some(&false) {
                return Err(format!("ZIP file shadows directory: {}", &entry.name[..i]));
            }
        }
    }
    Ok((archive, entries))
}

fn canonical_entry(file: &ZipFile<'_, impl Read>) -> Result<Entry, String> {
    let dir = file.is_dir();
    let raw = if dir {
        file.name().strip_suffix('/').unwrap_or(file.name())
    } else {
        file.name()
    };
    let name = percent_decode_str(raw)
        .decode_utf8()
        .map_err(|e| format!("invalid ZIP filename: {e}"))?
        .into_owned();
    if file.enclosed_name().is_none() || !safe_file_path(raw) || !safe_file_path(&name) {
        return Err(format!("unsafe ZIP path: {name}"));
    }
    if file.unix_mode().is_some_and(|mode| {
        let kind = mode & 0o170000;
        kind != 0 && kind != if dir { 0o040000 } else { 0o100000 }
    }) {
        return Err(format!("non-regular ZIP entry: {name}"));
    }
    Ok(Entry { name, is_dir: dir })
}

fn safe_path_bytes(name: &[u8]) -> bool {
    !name.is_empty()
        && !name.starts_with(b"/")
        && !name
            .iter()
            .any(|b| b.is_ascii_control() || matches!(b, b'\\' | b':'))
        && name
            .split(|b| *b == b'/')
            .all(|part| !part.is_empty() && part != b"." && part != b"..")
}

/// Canonical references are already decoded in SIQ XML; never decode them again.
pub(crate) fn safe_file_path(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_PATH_BYTES
        && !name.starts_with('/')
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

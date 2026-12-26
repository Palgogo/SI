use percent_encoding::percent_decode_str;
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
};
use tempfile::TempDir;
use zip::ZipArchive;

const MAX_ENTRIES: usize = 4096;
const MAX_MEDIA_BYTES: u64 = 512 * 1024 * 1024;

/// SIQ media collections eligible for native playback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaKind {
    Audio,
    Video,
}

impl MediaKind {
    fn folder(self) -> &'static str {
        match self {
            Self::Audio => "Audio",
            Self::Video => "Video",
        }
    }

    fn accepts(self, extension: &str) -> bool {
        match self {
            Self::Audio => matches!(
                extension,
                "mp3" | "wav" | "ogg" | "oga" | "opus" | "flac" | "m4a" | "aac" | "wma"
            ),
            Self::Video => matches!(
                extension,
                "mp4" | "m4v" | "mkv" | "webm" | "avi" | "mov" | "ogv" | "wmv" | "mpeg" | "mpg"
            ),
        }
    }
}

/// A local clip owned for the lifetime of a playback session.
///
/// A package entry is copied to a privately owned temporary directory with a generated
/// basename. Archive paths are never used as filesystem destinations.
#[derive(Debug)]
pub struct MediaAsset {
    path: PathBuf,
    kind: MediaKind,
    _temp: Option<TempDir>,
}

impl MediaAsset {
    /// Open an existing local file. No network URI input is accepted.
    pub fn from_local(path: impl AsRef<Path>, kind: MediaKind) -> Result<Self, String> {
        let path = fs::canonicalize(path.as_ref()).map_err(|e| format!("open media path: {e}"))?;
        extension(&path, kind)?;
        let metadata = fs::metadata(&path).map_err(|e| format!("inspect media: {e}"))?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err("media must be a non-empty local regular file".into());
        }
        Ok(Self {
            path,
            kind,
            _temp: None,
        })
    }

    /// Resolve a decoded SIQ v5 internal reference (e.g. "clip with spaces.mp4")
    /// inside the requested Audio/ or Video/ collection. A literal percent in
    /// the decoded reference is not decoded a second time.
    pub fn from_siq(
        reader: impl Read + Seek,
        kind: MediaKind,
        reference: &str,
    ) -> Result<Self, String> {
        if !safe_path(reference) || reference.ends_with('/') {
            return Err("unsafe media reference".into());
        }
        let extension = extension(Path::new(reference), kind)?;
        let target = format!("{}/{}", kind.folder(), reference);
        let mut archive = ZipArchive::new(reader).map_err(|e| format!("invalid SIQ ZIP: {e}"))?;
        if archive.len() > MAX_ENTRIES {
            return Err("too many entries in SIQ archive".into());
        }
        let mut names = HashSet::new();
        let mut selected = None;
        for index in 0..archive.len() {
            let file = archive
                .by_index(index)
                .map_err(|e| format!("ZIP entry: {e}"))?;
            let name = percent_decode_str(file.name())
                .decode_utf8()
                .map_err(|e| format!("invalid encoded ZIP name: {e}"))?;
            if !safe_path(&name) || file.enclosed_name().is_none() {
                return Err("unsafe ZIP entry path".into());
            }
            if !names.insert(name.trim_end_matches('/').to_owned()) {
                return Err(format!("duplicate decoded ZIP entry: {name}"));
            }
            if name == target {
                if file.is_dir()
                    || file.unix_mode().is_some_and(|mode| {
                        let file_type = mode & 0o170000;
                        file_type != 0 && file_type != 0o100000
                    })
                {
                    return Err("requested media is not a regular ZIP file".into());
                }
                selected = Some(index);
            }
        }
        let index = selected.ok_or_else(|| format!("missing media: {target}"))?;
        let file = archive
            .by_index(index)
            .map_err(|e| format!("read ZIP media: {e}"))?;
        let declared_size = file.size();
        if declared_size == 0 || declared_size > MAX_MEDIA_BYTES {
            return Err("SIQ media must be non-empty and at most 512 MiB".into());
        }

        let temp = tempfile::Builder::new()
            .prefix("si-media-")
            .tempdir()
            .map_err(|e| format!("create private clip directory: {e}"))?;
        let path = temp.path().join(format!("clip.{extension}"));
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| format!("create temporary media: {e}"))?;
        // Never trust a ZIP size header alone. Stream only the one requested
        // asset and allow one extra byte to detect dishonest metadata.
        let copied = io::copy(&mut file.take(declared_size + 1), &mut output)
            .map_err(|e| format!("copy bounded SIQ media: {e}"))?;
        output.flush().map_err(|e| format!("flush clip: {e}"))?;
        if copied != declared_size || copied > MAX_MEDIA_BYTES {
            return Err("ZIP media size mismatch or 512 MiB limit exceeded".into());
        }
        drop(output);
        Ok(Self {
            path,
            kind,
            _temp: Some(temp),
        })
    }

    /// Load an SIQ in place, without unpacking the package to the project directory.
    pub fn from_siq_file(
        path: impl AsRef<Path>,
        kind: MediaKind,
        reference: &str,
    ) -> Result<Self, String> {
        let file = File::open(path.as_ref()).map_err(|e| format!("open SIQ: {e}"))?;
        Self::from_siq(file, kind, reference)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn kind(&self) -> MediaKind {
        self.kind
    }
}

fn extension(path: &Path, kind: MediaKind) -> Result<String, String> {
    let extension = path
        .extension()
        .and_then(|part| part.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or("media requires a recognized file extension")?;
    if !kind.accepts(&extension) {
        return Err(format!(
            "extension .{extension} is unsupported for {kind:?}"
        ));
    }
    Ok(extension)
}

fn safe_path(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains(['\\', '\0', ':'])
        && name
            .trim_end_matches('/')
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use zip::write::SimpleFileOptions;

    fn package(entries: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(bytes).unwrap();
        }
        let mut cursor = writer.finish().unwrap();
        cursor.set_position(0);
        cursor
    }

    #[test]
    fn resolves_encoded_name_and_removes_only_private_clip_on_drop() {
        let asset = MediaAsset::from_siq(
            package(&[
                ("Audio/example%20sound.wav", b"fixture"),
                ("Video/other.mp4", b"other"),
            ]),
            MediaKind::Audio,
            "example sound.wav",
        )
        .unwrap();
        let path = asset.path().to_owned();
        assert_eq!(path.file_name().unwrap(), "clip.wav");
        assert_eq!(fs::read(&path).unwrap(), b"fixture");
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        drop(asset);
        assert!(!path.exists());
    }

    #[test]
    fn rejects_encoded_traversal_and_duplicate_decoded_names() {
        assert!(
            MediaAsset::from_siq(
                package(&[
                    ("Audio/clip.wav", b"one"),
                    ("Audio/%2e%2e/evil.wav", b"two")
                ]),
                MediaKind::Audio,
                "clip.wav",
            )
            .is_err()
        );
        assert!(
            MediaAsset::from_siq(
                package(&[("Audio/a%20b.wav", b"one"), ("Audio/a b.wav", b"two")]),
                MediaKind::Audio,
                "a b.wav",
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_wrong_collection_empty_or_playlist_assets() {
        assert!(
            MediaAsset::from_siq(
                package(&[("Video/clip.mp4", b"one")]),
                MediaKind::Audio,
                "clip.mp4",
            )
            .is_err()
        );
        assert!(
            MediaAsset::from_siq(
                package(&[("Audio/clip.wav", b"")]),
                MediaKind::Audio,
                "clip.wav",
            )
            .is_err()
        );
        assert!(
            MediaAsset::from_siq(
                package(&[("Video/stream.m3u8", b"playlist")]),
                MediaKind::Video,
                "stream.m3u8",
            )
            .is_err()
        );
    }
}

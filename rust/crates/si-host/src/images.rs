//! Bounded still-image decoding for the native presenter.
//!
//! Real packs carry PNG, JPEG, WebP, GIF and AVIF pictures, often hundreds of
//! them. Every picture is fully decoded once at load so a broken file is
//! rejected before the game starts, but only the encoded bytes are kept. The
//! pixels of a picture are decoded again when it is on screen and released
//! when it leaves, so memory stays bounded by what is visible.
use iced::widget::image::Handle;
use image::{
    DynamicImage, ImageFormat,
    codecs::png::PngDecoder,
    imageops::FilterType,
    io::{Limits, Reader},
};
use std::{cell::OnceCell, collections::HashMap, io::Cursor};

const MAX_ENCODED: u64 = 32 * 1024 * 1024;
/// Largest source side accepted from a pack.
const MAX_SOURCE_SIDE: u32 = 16_384;
/// Largest side kept for display; bigger pictures are scaled down.
const MAX_SIDE: u32 = 4096;
const MAX_ALLOC: u64 = 512 * 1024 * 1024;

struct Entry {
    bytes: Vec<u8>,
    format: ImageFormat,
    handle: OnceCell<Handle>,
}

#[derive(Default)]
pub struct ImageStore {
    entries: HashMap<String, Entry>,
}

impl ImageStore {
    /// Decoded pixels of `reference`, decoding on first use.
    pub fn get(&self, reference: &str) -> Option<&Handle> {
        let entry = self.entries.get(reference)?;
        Some(entry.handle.get_or_init(|| {
            decode(&entry.bytes, entry.format)
                // Validated at load; a failure here means memory pressure.
                .unwrap_or_else(|_| Handle::from_rgba(1, 1, vec![0, 0, 0, 255]))
        }))
    }

    /// Drop decoded pixels of every picture that is not in `keep`.
    pub fn retain_decoded(&mut self, keep: &[&str]) {
        for (reference, entry) in &mut self.entries {
            if entry.handle.get().is_some() && !keep.contains(&reference.as_str()) {
                entry.handle = OnceCell::new();
            }
        }
    }

    pub fn decoded_count(&self) -> usize {
        self.entries
            .values()
            .filter(|entry| entry.handle.get().is_some())
            .count()
    }
}

pub(super) fn decode_referenced(
    references: Vec<String>,
    mut assets: HashMap<String, Vec<u8>>,
) -> Result<ImageStore, String> {
    let mut store = ImageStore::default();
    for reference in references {
        let bytes = assets
            .remove(&reference)
            .ok_or_else(|| format!("missing internal image Images/{reference}"))?;
        let format = validate(&bytes).map_err(|error| format!("image {reference}: {error}"))?;
        store.entries.insert(
            reference,
            Entry {
                bytes,
                format,
                handle: OnceCell::new(),
            },
        );
    }
    Ok(store)
}

fn validate(bytes: &[u8]) -> Result<ImageFormat, String> {
    if bytes.len() as u64 > MAX_ENCODED {
        return Err("encoded image exceeds 32 MiB limit".into());
    }
    // Sniff bytes rather than trusting archive filenames or a claimed extension.
    let format = image::guess_format(bytes).map_err(|e| e.to_string())?;
    if !matches!(
        format,
        ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::WebP
            | ImageFormat::Gif
            | ImageFormat::Avif
    ) {
        return Err(format!(
            "{format:?} is not supported; use PNG, JPEG, WebP, GIF or AVIF"
        ));
    }
    if format == ImageFormat::Png {
        let decoder =
            PngDecoder::with_limits(Cursor::new(bytes), limits()).map_err(|e| e.to_string())?;
        if decoder.is_apng() {
            return Err("animated PNG is not supported as a still image".into());
        }
    }
    // A full decode proves the file is not truncated or corrupt.
    decode(bytes, format)?;
    Ok(format)
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_SIDE);
    limits.max_image_height = Some(MAX_SOURCE_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    limits
}

fn decode(bytes: &[u8], format: ImageFormat) -> Result<Handle, String> {
    if format == ImageFormat::Avif {
        return decode_avif(bytes);
    }
    let mut reader = Reader::with_format(Cursor::new(bytes), format);
    reader.limits(limits());
    let (width, height) = Reader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|e| e.to_string())?;
    if width == 0 || height == 0 || width > MAX_SOURCE_SIDE || height > MAX_SOURCE_SIDE {
        return Err(format!("image size {width}x{height} is not supported"));
    }
    // GIF and WebP animations show their first frame, as a still picture.
    let mut picture: DynamicImage = reader.decode().map_err(|e| e.to_string())?;
    if picture.width() > MAX_SIDE || picture.height() > MAX_SIDE {
        picture = picture.resize(MAX_SIDE, MAX_SIDE, FilterType::Triangle);
    }
    let rgba = picture.into_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(Handle::from_rgba(width, height, rgba.into_raw()))
}

/// image 0.24 (shared with iced) reads only 8-bit AVIF; packs also carry
/// 10-bit AVIF, so AVIF goes through image 0.25 and system dav1d.
fn decode_avif(bytes: &[u8]) -> Result<Handle, String> {
    let mut reader =
        image25::ImageReader::with_format(Cursor::new(bytes), image25::ImageFormat::Avif);
    let mut limits = image25::Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_SIDE);
    limits.max_image_height = Some(MAX_SOURCE_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let mut picture = reader.decode().map_err(|e| e.to_string())?;
    if picture.width() > MAX_SIDE || picture.height() > MAX_SIDE {
        picture = picture.resize(MAX_SIDE, MAX_SIDE, image25::imageops::FilterType::Triangle);
    }
    let rgba = picture.into_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(Handle::from_rgba(width, height, rgba.into_raw()))
}

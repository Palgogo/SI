//! Bounded PNG/JPEG decoding for the native presenter.
use iced::widget::image::Handle;
use image::{
    ImageDecoder, ImageFormat,
    codecs::png::PngDecoder,
    io::{Limits, Reader},
};
use std::{collections::HashMap, io::Cursor};

const MAX_ENCODED: u64 = 12 * 1024 * 1024;
const MAX_SIDE: u32 = 4096;
const MAX_PIXELS: u64 = 12 * 1024 * 1024;
const MAX_DECODED_BYTES: u64 = 128 * 1024 * 1024;

pub(super) fn decode_referenced(
    references: Vec<String>,
    mut assets: HashMap<String, Vec<u8>>,
) -> Result<HashMap<String, Handle>, String> {
    let mut result = HashMap::new();
    let mut remaining = MAX_DECODED_BYTES;
    for reference in references {
        let bytes = assets
            .remove(&reference)
            .ok_or_else(|| format!("missing internal image Images/{reference}"))?;
        let handle = decode_image(&bytes, &mut remaining)
            .map_err(|error| format!("image {reference}: {error}"))?;
        result.insert(reference, handle);
    }
    Ok(result)
}

fn decode_image(bytes: &[u8], remaining: &mut u64) -> Result<Handle, String> {
    if bytes.len() as u64 > MAX_ENCODED {
        return Err("encoded image exceeds 12 MiB limit".into());
    }
    // Sniff bytes rather than trusting archive filenames or a claimed extension.
    let format = image::guess_format(bytes).map_err(|e| e.to_string())?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
        return Err("only PNG and JPEG image questions are supported".into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    // Allow intermediate 16-bit PNG pixels but still constrain decoder allocations.
    limits.max_alloc = Some(96 * 1024 * 1024);
    let (width, height) = if format == ImageFormat::Png {
        let decoder = PngDecoder::with_limits(Cursor::new(bytes), limits.clone())
            .map_err(|e| e.to_string())?;
        if decoder.is_apng() {
            return Err("animated PNG is not supported as a still image".into());
        }
        decoder.dimensions()
    } else {
        Reader::with_format(Cursor::new(bytes), format)
            .into_dimensions()
            .map_err(|e| e.to_string())?
    };
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err("image dimensions exceed decoding budget".into());
    }
    let pixels = u64::from(width) * u64::from(height);
    let decoded = pixels * 4;
    if pixels > MAX_PIXELS || decoded > *remaining {
        return Err("image dimensions exceed decoding budget".into());
    }
    let mut reader = Reader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let decoded_image = reader.decode().map_err(|e| e.to_string())?.into_rgba8();
    if decoded_image.dimensions() != (width, height) {
        return Err("image dimensions changed during decoding".into());
    }
    let rgba = decoded_image.into_raw();
    if rgba.len() as u64 != decoded {
        return Err("unexpected decoded RGBA size".into());
    }
    *remaining -= decoded;
    Ok(Handle::from_rgba(width, height, rgba))
}

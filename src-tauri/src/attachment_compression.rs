//! Bounded, full-resolution optimization for receipt uploads.
use crate::error::{AppError, AppResult};
use image::{
    codecs::{jpeg::JpegEncoder, webp::WebPEncoder}, DynamicImage, ImageDecoder,
    ImageEncoder, ImageFormat, ImageReader, Limits,
};
use std::io::{self, Cursor, Write};

const MAX_DIMENSION: u32 = 8192;
const MAX_PIXELS: u64 = 16_000_000;
const MAX_DECODE_BYTES: u64 = MAX_PIXELS * 8;
const MIN_OPTIMIZE_BYTES: usize = 16 * 1024;

pub(crate) fn decode_image(bytes: &[u8], format: ImageFormat) -> AppResult<DynamicImage> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    let invalid = |error: image::ImageError| {
        AppError::Validation(format!("Image is malformed or exceeds attachment limits: {error}"))
    };
    let decoder = reader.into_decoder().map_err(invalid)?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(AppError::Validation("Image exceeds the 16 megapixel attachment limit".into()));
    }
    DynamicImage::from_decoder(decoder).map_err(invalid)
}

struct SizeLimitedOutput {
    limit: usize,
    bytes: Vec<u8>,
}

impl SizeLimitedOutput {
    fn new(limit: usize) -> Self {
        Self { limit, bytes: Vec::new() }
    }
}

impl Write for SizeLimitedOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(io::Error::other("Encoded attachment is not smaller"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

// Only transcode ordinary screenshot PNGs. Preserve animation, ancillary document
// metadata, profiles and uncommon chunks by keeping the original container.
fn plain_png(mut bytes: &[u8]) -> bool {
    bytes = &bytes[8..];
    while bytes.len() >= 12 {
        let length = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
        let Some(rest) = length.checked_add(12).and_then(|n| bytes.get(n..)) else {
            return false;
        };
        match &bytes[4..8] {
            b"IEND" => return length == 0 && rest.is_empty(),
            b"IHDR" | b"PLTE" | b"IDAT" | b"tRNS" | b"sRGB" => bytes = rest,
            _ => return false,
        }
    }
    false
}

// Preserve JPEGs with EXIF, ICC, editorial metadata or possible signed provenance.
// Ordinary JFIF is sufficient for the photo path.
fn plain_jpeg(bytes: &[u8]) -> bool {
    if !bytes.ends_with(&[0xff, 0xd9]) { return false; }
    let mut rest = &bytes[2..];
    while let [0xff, marker, data @ ..] = rest {
        if *marker == 0xff {
            rest = &rest[1..];
            continue;
        }
        let Some(head) = data.get(..2) else { return false; };
        let length = u16::from_be_bytes([head[0], head[1]]) as usize;
        if length < 2 { return false; }
        let Some(segment) = data.get(2..length) else { return false; };
        match marker {
            0xda => {
                // Only one metadata-free scan. Keep progressive or unusually
                // structured JPEGs intact rather than dropping unknown segments.
                let scan = &data[length..];
                return scan.len() >= 2 && scan[..scan.len() - 2].windows(2)
                    .all(|pair| pair[0] != 0xff || matches!(pair[1], 0x00 | 0xd0..=0xd7));
            }
            0xe0 if segment.starts_with(b"JFIF\0") && segment.len() == 14 => {}
            0xe0..=0xef | 0xfe => return false,
            _ => {}
        }
        rest = &data[length..];
    }
    false
}

// Compare every channel and bound error separately for each small tile so a
// blank background cannot hide poor reproduction of small text elsewhere.
fn photo_quality_ok(original: &image::RgbImage, candidate: &image::RgbImage) -> bool {
    if original.dimensions() != candidate.dimensions() { return false; }
    let (width, height) = original.dimensions();
    for top in (0..height).step_by(16) {
        for left in (0..width).step_by(16) {
            let right = (left + 16).min(width);
            let bottom = (top + 16).min(height);
            let mut error = 0u32;
            for y in top..bottom {
                for x in left..right {
                    let a = original.get_pixel(x, y).0;
                    let b = candidate.get_pixel(x, y).0;
                    for (a, b) in a.into_iter().zip(b) {
                        let delta = u32::from(a.abs_diff(b));
                        if delta > 32 { return false; }
                        error += delta;
                    }
                }
            }
            if error > 6 * (right - left) * (bottom - top) { return false; }
        }
    }
    true
}

/// Returns smaller validated bytes, or None if the safe choice is the original.
pub(crate) fn optimize(bytes: &[u8], format: ImageFormat, image: &DynamicImage) -> Option<Vec<u8>> {
    if bytes.len() < MIN_OPTIMIZE_BYTES { return None; }
    let (width, height) = (image.width(), image.height());
    match format {
        ImageFormat::Png if image.color().bytes_per_pixel() == image.color().channel_count() && plain_png(bytes) => {
            let rgba;
            let (pixels, color) = match image {
                DynamicImage::ImageRgb8(rgb) => (rgb.as_raw().as_slice(), image::ExtendedColorType::Rgb8),
                _ => {
                    rgba = image.to_rgba8();
                    (rgba.as_raw().as_slice(), image::ExtendedColorType::Rgba8)
                }
            };
            let mut out = SizeLimitedOutput::new(bytes.len() - 1);
            WebPEncoder::new_lossless(&mut out).write_image(pixels, width, height, color).ok()?;
            let decoded = decode_image(&out.bytes, ImageFormat::WebP).ok()?;
            // Account for any encoder normalization of transparent RGB values.
            let same = match image {
                DynamicImage::ImageRgb8(rgb) => decoded.into_rgb8() == *rgb,
                _ => decoded.into_rgba8().as_raw() == pixels,
            };
            same.then_some(out.bytes)
        }
        ImageFormat::Jpeg if plain_jpeg(bytes) => {
            let src_rgb;
            let src = match image {
                DynamicImage::ImageRgb8(rgb) => rgb,
                _ => { src_rgb = image.to_rgb8(); &src_rgb }
            };
            // A small savings does not justify another lossy generation.
            let max_size = bytes.len() - bytes.len() / 20;
            let mut best: Option<Vec<u8>> = None;
            for quality in [86, 92, 97] {
                let mut out = SizeLimitedOutput::new(best.as_ref().map_or(max_size, |b| b.len() - 1));
                if JpegEncoder::new_with_quality(&mut out, quality)
                    .encode(src.as_raw(), width, height, image::ExtendedColorType::Rgb8).is_err() {
                    continue;
                }
                if let Ok(decoded) = decode_image(&out.bytes, ImageFormat::Jpeg) {
                    if photo_quality_ok(src, &decoded.into_rgb8()) { best = Some(out.bytes); }
                }
            }
            best
        }
        _ => None,
    }
}

use image::{codecs::png::{CompressionType, FilterType, PngEncoder}, ExtendedColorType, ImageEncoder};

/// Synthetic receipt raster with a light background, dense dark glyph-like
/// strokes and accent bars. Two PNG encodings are used to exercise aliasing.
pub fn receipt_png(alternate_encoding: bool, slightly_changed: bool) -> Vec<u8> {
    let (width, height) = (900, 700);
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let ink = (60..840).contains(&x) && (90..630).contains(&y)
                && (y % 31) < 8 && (x * 7 + y * 11) % 19 < 7;
            let color = if slightly_changed && x < 8 && y < 8 {
                [244, 239, 218]
            } else if y < 56 {
                [15, 63, 82]
            } else if ink {
                [28, 40, 43]
            } else {
                [251, 249, 242]
            };
            pixels.extend_from_slice(&color);
        }
    }
    let mut bytes = Vec::new();
    let filter = if alternate_encoding { FilterType::Up } else { FilterType::NoFilter };
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, filter)
        .write_image(&pixels, width, height, ExtendedColorType::Rgb8)
        .unwrap();
    bytes
}

use image::{DynamicImage, ImageFormat};
use image_bucket_core::{Error, Result};
use std::io::Cursor;
use std::path::Path;

/// Decode an image from raw bytes in memory.
///
/// # Errors
///
/// Returns [`Error::ImageError`] if the bytes cannot be decoded as a supported image format.
pub fn decode_image(bytes: &[u8]) -> Result<DynamicImage> {
    image::load_from_memory(bytes).map_err(|e| Error::ImageError(e.to_string()))
}

/// Read image dimensions `(width, height)` from a file path without decoding the full image.
///
/// # Errors
///
/// Returns [`Error::ImageError`] if the file cannot be read or its dimensions cannot be determined.
pub fn image_dimensions(path: impl AsRef<Path>) -> Result<(u32, u32)> {
    image::image_dimensions(path).map_err(|e| Error::ImageError(e.to_string()))
}

/// Resize an image to target dimensions if needed using Lanczos3 filtering.
#[must_use]
pub fn resize_image(
    original: &DynamicImage,
    target_width: u32,
    target_height: u32,
) -> DynamicImage {
    if original.width() == target_width && original.height() == target_height {
        return original.clone();
    }

    original.resize_exact(
        target_width,
        target_height,
        image::imageops::FilterType::Lanczos3,
    )
}

/// Convert an image to AVIF format.
///
/// # Errors
///
/// Returns [`Error::ImageError`] if encoding fails.
pub fn to_avif(image: &DynamicImage) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut buffer), ImageFormat::Avif)
        .map_err(|e| Error::ImageError(e.to_string()))?;
    Ok(buffer)
}

/// Convert an image to WebP format.
///
/// # Errors
///
/// Returns [`Error::ImageError`] if encoding fails.
pub fn to_webp(image: &DynamicImage) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut buffer), ImageFormat::WebP)
        .map_err(|e| Error::ImageError(e.to_string()))?;
    Ok(buffer)
}

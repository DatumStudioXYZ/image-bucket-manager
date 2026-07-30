use crate::errors::Result;
use image::{DynamicImage, ImageFormat};
use std::io::Cursor;

/// Resize an image to target dimensions if needed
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

/// Convert an image to AVIF format (simplified implementation)
pub fn to_avif(image: &DynamicImage) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    image.write_to(&mut Cursor::new(&mut buffer), ImageFormat::Avif)?;
    Ok(buffer)
}

/// Convert an image to WebP format
pub fn to_webp(image: &DynamicImage) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    image.write_to(&mut Cursor::new(&mut buffer), ImageFormat::WebP)?;
    Ok(buffer)
}

use crate::gpu::{self, GPU_PIXEL_THRESHOLD};
use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer, images::Image as FirImage};
use image::{DynamicImage, RgbaImage};
use image_bucket_core::{Error, Result};
use rgb::FromSlice;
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

/// Resize an image to target dimensions using Lanczos3 filtering.
///
/// Automatically uses GPU compute shaders (`wgpu`) for images at or above
/// [`GPU_PIXEL_THRESHOLD`] when a GPU is available, falling back to SIMD-accelerated
/// CPU resizing (`fast_image_resize` with NEON/AVX2/SSE4.1).
#[must_use]
pub fn resize_image(
    original: &DynamicImage,
    target_width: u32,
    target_height: u32,
) -> DynamicImage {
    if original.width() == target_width && original.height() == target_height {
        return original.clone();
    }

    let src_pixels = u64::from(original.width()) * u64::from(original.height());
    let dst_pixels = u64::from(target_width) * u64::from(target_height);

    if src_pixels.max(dst_pixels) >= GPU_PIXEL_THRESHOLD {
        let rgba = original.to_rgba8();
        if let Some(resized) = gpu::try_resize_gpu(&rgba, target_width, target_height) {
            return DynamicImage::ImageRgba8(resized);
        }
    }

    resize_simd(original, target_width, target_height).unwrap_or_else(|| {
        original.resize_exact(
            target_width,
            target_height,
            image::imageops::FilterType::Lanczos3,
        )
    })
}

/// SIMD-accelerated CPU Lanczos3 resize via `fast_image_resize` (NEON / AVX2 / SSE4.1).
fn resize_simd(
    original: &DynamicImage,
    target_width: u32,
    target_height: u32,
) -> Option<DynamicImage> {
    let rgba = original.to_rgba8();
    let src_image = FirImage::from_vec_u8(
        rgba.width(),
        rgba.height(),
        rgba.into_raw(),
        fast_image_resize::PixelType::U8x4,
    )
    .ok()?;

    let mut dst_image = FirImage::new(
        target_width,
        target_height,
        fast_image_resize::PixelType::U8x4,
    );

    let mut resizer = Resizer::new();
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
    resizer.resize(&src_image, &mut dst_image, &options).ok()?;

    RgbaImage::from_raw(target_width, target_height, dst_image.into_vec())
        .map(DynamicImage::ImageRgba8)
}

/// Convert an image to AVIF format using multi-threaded SIMD encoding (`ravif`).
///
/// # Errors
///
/// Returns [`Error::ImageError`] if encoding fails.
pub fn to_avif(image: &DynamicImage) -> Result<Vec<u8>> {
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let img = ravif::Img::new(rgba.as_raw().as_rgba(), width as usize, height as usize);

    let encoded = ravif::Encoder::new()
        .with_quality(80.0)
        .with_speed(6)
        .with_num_threads(None)
        .encode_rgba(img)
        .map_err(|e| Error::ImageError(e.to_string()))?;

    Ok(encoded.avif_file)
}

/// Convert an image to WebP format using SIMD-accelerated `libwebp`.
///
/// # Errors
///
/// Returns [`Error::ImageError`] if encoding fails.
pub fn to_webp(image: &DynamicImage) -> Result<Vec<u8>> {
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let encoder = webp::Encoder::from_rgba(rgba.as_raw(), width, height);
    let encoded = encoder.encode(80.0);
    Ok(encoded.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn sample_image(w: u32, h: u32) -> DynamicImage {
        let mut img = RgbaImage::new(w, h);
        for (x, y, pixel) in img.enumerate_pixels_mut() {
            let r = ((x * 255) / w.max(1)) as u8;
            let g = ((y * 255) / h.max(1)) as u8;
            let b = (((x + y) * 127) / (w + h).max(1)) as u8;
            *pixel = Rgba([r, g, b, 255]);
        }
        DynamicImage::ImageRgba8(img)
    }

    #[test]
    fn test_resize_small_simd() {
        let img = sample_image(100, 80);
        let resized = resize_image(&img, 50, 40);
        assert_eq!(resized.width(), 50);
        assert_eq!(resized.height(), 40);
    }

    #[test]
    fn test_resize_large_gpu_or_simd() {
        let img = sample_image(512, 512);
        let resized = resize_image(&img, 256, 256);
        assert_eq!(resized.width(), 256);
        assert_eq!(resized.height(), 256);
    }

    #[test]
    fn test_gpu_matches_simd_closely_when_available() {
        let img = sample_image(300, 200);
        let rgba = img.to_rgba8();
        if let Some(gpu_out) = gpu::try_resize_gpu(&rgba, 150, 100) {
            let simd_out = resize_simd(&img, 150, 100).unwrap().to_rgba8();
            assert_eq!(gpu_out.dimensions(), simd_out.dimensions());
            let max_diff = gpu_out
                .as_raw()
                .iter()
                .zip(simd_out.as_raw().iter())
                .map(|(&a, &b)| a.abs_diff(b))
                .max()
                .unwrap_or(0);
            assert!(
                max_diff <= 4,
                "GPU and SIMD Lanczos3 outputs diverged by {max_diff}"
            );
        }
    }

    #[test]
    fn test_to_avif_and_webp() {
        let img = sample_image(64, 64);
        let avif = to_avif(&img).expect("AVIF encoding should succeed");
        assert!(!avif.is_empty());
        // AVIF ISO BMFF container has "ftyp" at bytes 4..8
        assert_eq!(&avif[4..8], b"ftyp");

        let webp = to_webp(&img).expect("WebP encoding should succeed");
        assert!(!webp.is_empty());
        assert_eq!(&webp[0..4], b"RIFF");
        assert_eq!(&webp[8..12], b"WEBP");
    }
}

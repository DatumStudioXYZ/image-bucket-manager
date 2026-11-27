//! Image transcoding (Lanczos3 resizing, AVIF/WebP encoding) and BLAKE3 hashing.

#![allow(clippy::multiple_crate_versions)]

pub mod hash_utils;
pub mod image_processor;

pub use hash_utils::compute_hash;
pub use image::DynamicImage;
pub use image_processor::{decode_image, image_dimensions, resize_image, to_avif, to_webp};

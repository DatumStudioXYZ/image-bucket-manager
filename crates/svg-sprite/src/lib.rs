//! SVG sprite sheet generator library.
//!
//! Parses a directory of `.svg` files, normalizes dimensions and `viewBox`,
//! sanitizes and rewrites internal IDs to `data-id`, and emits a combined
//! `<svg><defs><pattern .../></defs></svg>` sprite sheet.

#![allow(clippy::multiple_crate_versions)]

pub mod error;
pub mod svg;

pub use error::AppError;
pub use svg::{RunOpts, process_with_opts, watch_event, watch_poll, watch_with_opts};

impl From<AppError> for image_bucket_core::Error {
    fn from(e: AppError) -> Self {
        Self::SpriteError(e.to_string())
    }
}

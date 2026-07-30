//! # s3_image_uploader_lib
//!
//! This library processes an image file, creates multiple compressed variants (AVIF and WebP),
//! and uploads them to an S3-compatible storage along with JSON and YAML metadata.
//!
//! # Public API
//!
//! - [`S3Config`]: Configuration for the S3 connection.
//! - [`DefaultSizesBuilder`]: A builder for specifying additional image sizes.
//! - [`OverridePolicy`]: Specifies how to handle existing files.
//! - [`upload_image_variants`]: The main function that performs image processing and uploading.
//! - [`S3UploaderError`] and [`Result`]: Error type and result alias.
//!
//! See the documentation on each type for more details.

mod bucket_client;
mod config;
mod errors;
mod hash_utils;
mod image;
mod image_processor;
mod metadata;
mod uploader;

pub use config::{BucketConfig, DefaultSizesBuilder, OverridePolicy};
pub use errors::{Error, Result};
pub use std::path::{Path, PathBuf};

pub async fn process_directory(path: impl AsRef<Path>, config: &BucketConfig) -> Result<()> {
    let entries = std::fs::read_dir(path)?;

    let client = crate::bucket_client::create_aws_s3_client(config).await?;

    for entry in entries {
        let entry = entry?;
        let path = entry.path();

        if path.is_file() {
            crate::uploader::upload_image_variants(
                path,
                &client,
                &[("large", 1024), ("medium", 512)],
                Some(OverridePolicy::Existing),
            )
            .await?;
        }
    }

    Ok(())
}

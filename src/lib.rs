//! Processes images, creates AVIF and WebP variants, and uploads them
//! to an S3-compatible bucket along with JSON and YAML metadata.
//!
//! # Public API
//!
//! - [`BucketConfig`]: Configuration for the S3 connection.
//! - [`DefaultSizesBuilder`]: A builder for specifying additional image sizes.
//! - [`OverridePolicy`]: Specifies how to handle existing files.
//! - [`upload_image_variants`]: The main function that performs image processing and uploading.
//! - [`Error`] and [`Result`]: Error type and result alias.

mod bucket_client;
mod config;
mod config_file;
mod errors;
mod folder;
mod hash_utils;
mod image;
mod image_processor;
mod metadata;
mod uploader;

pub use bucket_client::{create_aws_s3_client, AwsS3Client, BucketClient};
pub use config::{
    AiProvider, AiSettings, BucketConfig, CliOverrides, DefaultSizesBuilder, EnvVars,
    OverridePolicy, ResolvedConfig, resolve_config,
};
pub use config_file::{find_in_dir, parse_file, AiConfig, FileConfig, SizeEntry};
pub use folder::{
    is_image_file, ImageEntry, ImageFolder, DEFAULT_DIR, FAILED_DIR, IMAGE_EXTENSIONS,
    PROCESSED_DIR,
};
pub use errors::{Error, Result};
pub use image::{ImageDetail, UploadPayload};
pub use std::path::{Path, PathBuf};
pub use metadata::remove_from_picture_yaml;
pub use uploader::{delete_image, upload_image_variants};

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

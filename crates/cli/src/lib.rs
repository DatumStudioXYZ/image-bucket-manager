//! Processes images, creates AVIF and WebP variants, and uploads them
//! to an S3-compatible bucket along with JSON and YAML metadata.
//!
//! # Public API
//!
//! - [`BucketConfig`]: Configuration for the S3 connection.
//! - [`DefaultSizesBuilder`]: A builder for specifying additional image sizes.
//! - [`OverridePolicy`]: Specifies how to handle existing files.
//! - [`upload_image_variants`]: The main function that performs image processing and uploading.
//! - [`run_batch`]: Batch upload all images from a directory using [`ImageFolder`].
//! - [`Error`] and [`Result`]: Error type and result alias.

#![allow(clippy::multiple_crate_versions)]

mod bucket_client;
pub mod cli;
mod config;
mod config_file;
mod errors;
mod extract;
mod folder;
mod hash_utils;
mod image;
mod image_processor;
mod init;
mod metadata;
mod uploader;

pub use bucket_client::{AwsS3Client, BucketClient, create_aws_s3_client};
pub use cli::{Cli, Commands};
pub use config::{
    AiProvider, AiSettings, BucketConfig, CliOverrides, DefaultSizesBuilder, EnvVars,
    OverridePolicy, ResolvedConfig, resolve_config,
};
pub use config_file::{AiConfig, FileConfig, SizeEntry, find_in_dir, parse_file};
pub use errors::{Error, Result};
pub use folder::{
    DEFAULT_DIR, FAILED_DIR, IMAGE_EXTENSIONS, ImageEntry, ImageFolder, PROCESSED_DIR,
    is_image_file,
};
pub use image::{ImageDetail, UploadPayload};
pub use init::run_init;
pub use metadata::remove_from_picture_yaml;
pub use std::path::{Path, PathBuf};
pub use uploader::{delete_image, upload_image_variants};

#[deprecated(
    since = "0.0.0-alpha1",
    note = "Use run_batch or ImageFolder + upload_image_variants directly"
)]
///
/// # Errors
///
/// Returns an error if the directory cannot be read or an upload fails.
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

/// Scan a directory and upload all image files using `ImageFolder`.
/// Returns `(uploaded_count, failed_count)`.
///
/// # Errors
///
/// Returns an error if the directory cannot be created or scanned.
pub async fn run_batch(
    dir: impl AsRef<Path>,
    client: &impl BucketClient,
    sizes: &[(String, u32)],
) -> Result<(u32, u32)> {
    let folder = ImageFolder::new(dir.as_ref().to_path_buf());
    folder.ensure_dirs()?;
    let entries = folder.scan()?;

    if entries.is_empty() {
        return Ok((0, 0));
    }

    let sizes_ref: Vec<(&str, u32)> = sizes.iter().map(|(l, w)| (l.as_str(), *w)).collect();

    let mut uploaded = 0u32;
    let mut failed = 0u32;

    for path in entries {
        match upload_image_variants(&path, client, &sizes_ref, Some(OverridePolicy::Existing)).await
        {
            Ok(_) => {
                folder.move_to_processed(&path)?;
                uploaded += 1;
            }
            Err(e) => {
                folder.move_to_failed(&path, &e.to_string())?;
                failed += 1;
            }
        }
    }

    Ok((uploaded, failed))
}

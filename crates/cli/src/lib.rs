//! Processes images, creates AVIF and WebP variants, generates SVG sprite
//! sheets, and uploads them to an S3-compatible bucket along with JSON and YAML
//! metadata.

#![allow(clippy::multiple_crate_versions)]

pub mod cli;
mod init;

pub use cli::{Cli, Commands, SpriteCommands};
pub use image_bucket_core::{
    AiConfig, AiProvider, AiSettings, BucketConfig, CliOverrides, DEFAULT_DIR, DefaultSizesBuilder,
    EnvVars, Error, FAILED_DIR, FileConfig, IMAGE_EXTENSIONS, ImageDetail, ImageEntry, ImageFolder,
    OverridePolicy, PROCESSED_DIR, ResolvedConfig, Result, SizeEntry, UploadPayload, find_in_dir,
    is_image_file, parse_file, resolve_config,
};
pub use image_bucket_svg as svg_sprite;
pub use image_bucket_transcoder as transcoder;
pub use image_bucket_uploader::{
    AwsS3Client, BucketClient, create_aws_s3_client, delete_image, extract,
    remove_from_picture_yaml, upload_image_variants,
};
pub use init::run_init;
pub use std::path::{Path, PathBuf};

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

    let client = create_aws_s3_client(config).await?;

    for entry in entries {
        let entry = entry?;
        let path = entry.path();

        if path.is_file() {
            upload_image_variants(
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

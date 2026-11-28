use crate::bucket_client::BucketClient;
use crate::metadata;
use image_bucket_core::{Error, ImageDetail, OverridePolicy, Result, UploadPayload};
use image_bucket_transcoder::{DynamicImage, hash_utils, image_processor};
use std::path::Path;

/// Asynchronously uploads image variants to S3, uploads a JSON payload,
/// and updates the `picture.yml` metadata file.
///
/// # Arguments
///
/// * `image_bytes` - The raw bytes of the image.
/// * `file_path` - A path (or virtual path) used to extract the base name.
/// * `s3_client` - An object implementing the internal `S3Client` trait (with embedded bucket).
/// * `default_sizes` - A slice of `(label, target_width)` tuples for additional image sizes.
/// * `override_policy` - Optional override policy; defaults to `OverridePolicy::None`.
///
/// # Returns
///
/// A `Result` containing an `UploadPayload` with the image hash and details for each uploaded variant.
///
/// # Errors
///
/// Returns an error if the image cannot be read or decoded, a variant cannot be
/// encoded, an upload fails, or metadata cannot be written.
pub async fn upload_image_variants(
    file_path: impl AsRef<Path>,
    s3_client: &impl BucketClient,
    default_sizes: &[(&str, u32)],
    override_policy: Option<OverridePolicy>,
) -> Result<UploadPayload> {
    let (_, payload) =
        upload_image_variants_inner(file_path, s3_client, default_sizes, override_policy, true)
            .await?;
    Ok(payload)
}

pub async fn upload_image_variants_without_catalog(
    file_path: impl AsRef<Path>,
    s3_client: &impl BucketClient,
    default_sizes: &[(&str, u32)],
    override_policy: Option<OverridePolicy>,
) -> Result<(String, UploadPayload)> {
    upload_image_variants_inner(file_path, s3_client, default_sizes, override_policy, false).await
}

async fn upload_image_variants_inner(
    file_path: impl AsRef<Path>,
    s3_client: &impl BucketClient,
    default_sizes: &[(&str, u32)],
    override_policy: Option<OverridePolicy>,
    update_catalog: bool,
) -> Result<(String, UploadPayload)> {
    let override_policy = override_policy.unwrap_or_default();
    let file_path = file_path.as_ref();

    let image_bytes = std::fs::read(file_path)?;

    // Compute the image hash.
    let original_hash = hash_utils::compute_hash(&image_bytes);

    // Decode the image.
    let original_image = image_processor::decode_image(&image_bytes)?;
    let original_width = original_image.width();
    let original_height = original_image.height();

    // Extract base name.
    let base_name = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");

    // Build target sizes (always include the original).
    let mut sizes: Vec<(&str, u32, u32)> = Vec::new();
    sizes.push(("original", original_width, original_height));
    for (label, target_width) in default_sizes {
        if original_width > *target_width {
            let target_height = (u64::from(original_height) * u64::from(*target_width)
                + u64::from(original_width) / 2)
                / u64::from(original_width);
            sizes.push((
                label,
                *target_width,
                u32::try_from(target_height).unwrap_or(u32::MAX),
            ));
        }
    }

    // Handle override policy
    check_override_policy(s3_client, base_name, &sizes, override_policy).await?;

    // Process images and upload
    let all_images =
        process_and_upload_images(s3_client, &original_image, base_name, &sizes).await?;

    // Create payload with image details
    let payload = UploadPayload {
        original_hash: original_hash.clone(),
        images: all_images,
    };

    // Upload JSON metadata
    metadata::upload_json_metadata(s3_client, base_name, &payload).await?;

    // Update YAML metadata
    if update_catalog {
        metadata::update_picture_yaml(s3_client, base_name, original_hash).await?;
    }

    Ok((base_name.to_string(), payload))
}

/// Check if files already exist based on the override policy
async fn check_override_policy<T: BucketClient>(
    s3_client: &T,
    base_name: &str,
    sizes: &[(&str, u32, u32)],
    policy: OverridePolicy,
) -> Result<()> {
    match policy {
        OverridePolicy::Existing => {
            let json_key = format!("{base_name}.json");
            let mut keys_to_delete = Vec::new();
            if let Ok(Some(bytes)) = s3_client.get_object(&json_key).await
                && let Ok(existing) = serde_json::from_slice::<UploadPayload>(&bytes)
            {
                for img in existing.images {
                    keys_to_delete.push(img.key);
                }
            } else {
                for (size_name, _, _) in sizes {
                    keys_to_delete.push(format!("{base_name}-{size_name}.avif"));
                    keys_to_delete.push(format!("{base_name}-{size_name}.webp"));
                }
            }
            keys_to_delete.push(json_key);

            for key in keys_to_delete {
                let _ = s3_client.delete_object(&key).await;
            }
            Ok(())
        }
        OverridePolicy::None => {
            let json_key = format!("{base_name}.json");
            if s3_client.object_exists(&json_key).await? {
                return Err(Error::Other(format!(
                    "File {} already exists in bucket {} and override is disabled",
                    json_key,
                    s3_client.bucket()
                )));
            }
            Ok(())
        }
    }
}

/// Delete an image and all its variants from the bucket.
///
/// # Errors
///
/// Returns an error if the metadata object cannot be retrieved or parsed, or if
/// any object deletion or metadata update fails.
pub async fn delete_image(s3_client: &impl BucketClient, base_name: &str) -> Result<()> {
    let json_key = format!("{base_name}.json");
    let metadata = s3_client
        .get_object(&json_key)
        .await?
        .ok_or_else(|| Error::Other(format!("No metadata found for '{base_name}'")))?;
    let payload: UploadPayload = serde_json::from_slice(&metadata)?;

    for img in &payload.images {
        s3_client.delete_object(&img.key).await?;
    }
    s3_client.delete_object(&json_key).await?;
    metadata::remove_from_picture_yaml(s3_client, base_name).await?;

    Ok(())
}

/// Process images to different formats and sizes in parallel, upload them, and return image details
async fn process_and_upload_images<T: BucketClient>(
    s3_client: &T,
    original_image: &DynamicImage,
    base_name: &str,
    sizes: &[(&str, u32, u32)],
) -> Result<Vec<ImageDetail>> {
    use rayon::prelude::*;

    let owned_image = original_image.clone();
    let owned_base = base_name.to_string();
    let owned_sizes: Vec<(String, u32, u32)> = sizes
        .iter()
        .map(|&(name, w, h)| (name.to_string(), w, h))
        .collect();

    let encoded_variants = tokio::task::spawn_blocking(move || {
        owned_sizes
            .par_iter()
            .map(|(size_name, width, height)| {
                let resized = image_processor::resize_image(&owned_image, *width, *height);
                let (avif_res, webp_res) = rayon::join(
                    || image_processor::to_avif(&resized),
                    || image_processor::to_webp(&resized),
                );
                let avif_data = avif_res?;
                let webp_data = webp_res?;
                let avif_key = format!("{owned_base}-{size_name}.avif");
                let webp_key = format!("{owned_base}-{size_name}.webp");
                Ok::<_, Error>((size_name.clone(), avif_key, avif_data, webp_key, webp_data))
            })
            .collect::<Result<Vec<_>>>()
    })
    .await
    .map_err(|e| Error::Other(format!("Image encoding task failed: {e}")))??;

    let mut all_images = Vec::with_capacity(encoded_variants.len() * 2);

    for (size_name, avif_key, avif_data, webp_key, webp_data) in encoded_variants {
        s3_client.upload(&avif_key, avif_data).await?;
        all_images.push(ImageDetail {
            key: avif_key,
            size: size_name.clone(),
            format: "avif".to_string(),
        });

        s3_client.upload(&webp_key, webp_data).await?;
        all_images.push(ImageDetail {
            key: webp_key,
            size: size_name,
            format: "webp".to_string(),
        });
    }

    Ok(all_images)
}

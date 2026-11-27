use crate::bucket_client::BucketClient;
use crate::errors::{Error, Result};
use crate::image::UploadPayload;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug)]
pub struct PictureRecord {
    pub base_name: String,
    pub hash: String,
}

/// Create and upload a JSON payload containing image details
pub async fn upload_json_metadata(
    s3_client: &impl BucketClient,
    base_name: &str,
    payload: &UploadPayload,
) -> Result<()> {
    let json_payload = serde_json::to_vec_pretty(payload)?;
    let json_key = format!("{base_name}.json");
    s3_client.upload(&json_key, json_payload).await
}

/// Update the picture.yml file with new image information
pub async fn update_picture_yaml<T>(s3_client: &T, base_name: &str, hash: String) -> Result<()>
where
    T: BucketClient,
{
    update_picture_yaml_batch(s3_client, &[(base_name.to_string(), hash)]).await
}

/// Update the picture.yml file with multiple image records in a single read-modify-write.
pub async fn update_picture_yaml_batch<T>(
    s3_client: &T,
    updates: &[(String, String)],
) -> Result<()>
where
    T: BucketClient,
{
    if updates.is_empty() {
        return Ok(());
    }

    let picture_key = "picture.yml";
    println!("  picture.yml: checking existing catalog");

    // Fetch existing records
    let mut records: Vec<PictureRecord> =
        if let Some(bytes) = s3_client.get_object(picture_key).await.map_err(|e| {
            Error::Other(format!("picture.yml: failed to read existing catalog: {e}"))
        })? {
            println!("  picture.yml: found existing catalog, parsing");
            serde_yaml::from_slice(&bytes)
                .map_err(|e| Error::Other(format!("picture.yml: failed to parse catalog: {e}")))?
        } else {
            println!("  picture.yml: catalog not found, creating a new one");
            Vec::new()
        };

    for (base_name, hash) in updates {
        records.retain(|r| r.base_name != *base_name);
        records.push(PictureRecord {
            base_name: base_name.clone(),
            hash: hash.clone(),
        });
    }

    // Serialize and upload
    let yaml_str = serde_yaml::to_string(&records)
        .map_err(|e| Error::Other(format!("picture.yml: failed to serialize catalog: {e}")))?;
    let yaml_payload = yaml_str.into_bytes();
    println!(
        "  picture.yml: uploading catalog ({} records)",
        records.len()
    );
    s3_client
        .upload(picture_key, yaml_payload)
        .await
        .map_err(|e| Error::Other(format!("picture.yml: failed to upload catalog: {e}")))?;
    println!("  picture.yml: upload complete");
    Ok(())
}

/// Remove a record from picture.yml by `base_name`
///
/// # Errors
///
/// Returns an error if `picture.yml` cannot be fetched, parsed, or uploaded.
pub async fn remove_from_picture_yaml(
    s3_client: &impl BucketClient,
    base_name: &str,
) -> Result<()> {
    let picture_key = "picture.yml";
    let mut records: Vec<PictureRecord> =
        if let Some(bytes) = s3_client.get_object(picture_key).await? {
            serde_yaml::from_slice(&bytes)?
        } else {
            return Ok(());
        };
    records.retain(|r| r.base_name != base_name);
    let yaml_str = serde_yaml::to_string(&records)?;
    let yaml_payload = yaml_str.into_bytes();
    s3_client.upload(picture_key, yaml_payload).await
}

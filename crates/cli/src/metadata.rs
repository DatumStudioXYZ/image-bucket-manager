use crate::bucket_client::BucketClient;
use crate::errors::Result;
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
    let picture_key = "picture.yml";

    // Fetch existing records
    let mut records: Vec<PictureRecord> =
        if let Some(bytes) = s3_client.get_object(picture_key).await? {
            serde_yaml::from_slice(&bytes)?
        } else {
            Vec::new()
        };

    // Remove existing record with same base name if present
    records.retain(|r| r.base_name != base_name);

    // Add new record
    records.push(PictureRecord {
        base_name: base_name.to_string(),
        hash,
    });

    // Serialize and upload
    let yaml_str = serde_yaml::to_string(&records)?;
    let yaml_payload = yaml_str.into_bytes();
    s3_client.upload(picture_key, yaml_payload).await
}

/// Remove a record from picture.yml by `base_name`
///
/// # Errors
///
/// Returns an error if `picture.yml` cannot be fetched, parsed, or uploaded.
pub async fn remove_from_picture_yaml(s3_client: &impl BucketClient, base_name: &str) -> Result<()> {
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

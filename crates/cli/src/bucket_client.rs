use crate::{config::BucketConfig, errors::Result};
use aws_sdk_s3::{
    config::Credentials,
    primitives::ByteStream,
    {Client, config::Region},
};
use std::future::Future;

/// `S3Client` trait defines the interface for interacting with S3-compatible storage
pub trait BucketClient: Send + Sync {
    /// Uploads data to the specified key.
    fn upload(&self, key: &str, data: Vec<u8>) -> impl Future<Output = Result<()>> + Send;
    /// Checks if an object exists for the specified key.
    fn object_exists(&self, key: &str) -> impl Future<Output = Result<bool>> + Send;
    /// Retrieves the object for the specified key, if it exists.
    fn get_object(&self, key: &str) -> impl Future<Output = Result<Option<Vec<u8>>>> + Send;
    /// Deletes the object for the specified key.
    fn delete_object(&self, key: &str) -> impl Future<Output = Result<()>> + Send;
    /// Lists objects with the given prefix.
    fn list_objects(&self, prefix: &str) -> impl Future<Output = Result<Vec<String>>> + Send;
    /// Returns the bucket name.
    fn bucket(&self) -> &str;
}

/// `AwsS3Client` provides an implementation of the `S3Client` trait using AWS SDK for S3.
/// It encapsulates an AWS S3 client and bucket name for interacting with S3-compatible storage.
pub struct AwsS3Client {
    client: Client,
    bucket: String,
}

impl AwsS3Client {
    /// Creates a new AWS S3 client instance.
    ///
    /// # Arguments
    ///
    /// * `client` - The AWS SDK S3 Client used for S3 operations
    /// * `bucket` - The name of the S3 bucket to interact with
    ///
    /// # Returns
    ///
    /// A new `AwsS3Client` instance configured with the provided client and bucket
    #[must_use]
    pub const fn new(client: Client, bucket: String) -> Self {
        Self { client, bucket }
    }
}

impl BucketClient for AwsS3Client {
    /// Uploads data to an S3 object with the specified key.
    ///
    /// # Arguments
    ///
    /// * `key` - The key (path) where the object will be stored in S3
    /// * `data` - The bytes to upload
    ///
    /// # Returns
    ///
    /// Result<()> indicating success or an `S3UploaderError` on failure
    async fn upload(&self, key: &str, data: Vec<u8>) -> Result<()> {
        let body = ByteStream::from(data);
        self.client
            .put_object()
            .bucket(&self.bucket)
            .key(key)
            .body(body)
            .send()
            .await?;
        Ok(())
    }

    /// Checks if an object exists in S3 at the specified key.
    ///
    /// # Arguments
    ///
    /// * `key` - The key to check for existence
    ///
    /// # Returns
    ///
    /// Result<bool> indicating if the object exists, or an `S3UploaderError` on failure
    async fn object_exists(&self, key: &str) -> Result<bool> {
        match self
            .client
            .head_object()
            .bucket(&self.bucket)
            .key(key)
            .send()
            .await
        {
            Ok(_) => Ok(true),
            Err(e) => {
                if e.to_string().contains("NotFound") {
                    Ok(false)
                } else {
                    Err(e.into())
                }
            }
        }
    }

    /// Retrieves an object's data from S3 for the specified key.
    ///
    /// # Arguments
    ///
    /// * `key` - The key of the object to retrieve
    ///
    /// # Returns
    ///
    /// Result<Option<Vec<u8>>> containing the object's bytes if found,
    /// None if the object doesn't exist, or an `S3UploaderError` on failure
    async fn get_object(&self, key: &str) -> Result<Option<Vec<u8>>> {
        match self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(key)
            .send()
            .await
        {
            Ok(output) => {
                let data = output.body.collect().await?;
                Ok(Some(data.into_bytes().to_vec()))
            }
            Err(e) => {
                let missing = e.as_service_error().is_some_and(|service_error| {
                    matches!(
                        service_error,
                        aws_sdk_s3::operation::get_object::GetObjectError::NoSuchKey(_)
                    )
                });
                if missing { Ok(None) } else { Err(e.into()) }
            }
        }
    }

    /// Deletes an object from S3 at the specified key.
    ///
    /// # Arguments
    ///
    /// * `key` - The key of the object to delete
    ///
    /// # Returns
    ///
    /// Result<()> indicating success or an `S3UploaderError` on failure
    async fn delete_object(&self, key: &str) -> Result<()> {
        self.client
            .delete_object()
            .bucket(&self.bucket)
            .key(key)
            .send()
            .await?;
        Ok(())
    }

    /// Lists objects in the bucket with the given prefix.
    ///
    /// # Arguments
    ///
    /// * `prefix` - The key prefix to filter objects by
    ///
    /// # Returns
    ///
    /// A list of object keys matching the prefix
    async fn list_objects(&self, prefix: &str) -> Result<Vec<String>> {
        let result = self
            .client
            .list_objects_v2()
            .bucket(&self.bucket)
            .prefix(prefix)
            .send()
            .await?;
        Ok(result
            .contents()
            .iter()
            .filter_map(|obj| obj.key().map(std::string::ToString::to_string))
            .collect())
    }

    /// Returns the name of the S3 bucket being used.
    ///
    /// # Returns
    ///
    /// A string slice containing the bucket name
    fn bucket(&self) -> &str {
        &self.bucket
    }
}

/// Creates a new AWS S3 client from the provided configuration.
///
/// # Arguments
///
/// * `s3_config` - The S3 configuration containing credentials and settings
///
/// # Returns
///
/// Result<AwsS3Client> containing the configured client or an `S3UploaderError` on failure
///
/// # Errors
///
/// Returns an error if the AWS SDK fails to load configuration or create the client.
pub async fn create_aws_s3_client(s3_config: &BucketConfig) -> Result<AwsS3Client> {
    let mut config_loader = aws_config::defaults(aws_config::BehaviorVersion::latest());
    if s3_config.region().is_empty() {
        config_loader = config_loader.region(Region::new("us-east-1".to_string()));
    } else {
        config_loader = config_loader.region(Region::new(s3_config.region().to_string()));
    }
    if let Some(url) = s3_config.endpoint_url()
        && url != "aws"
    {
        config_loader = config_loader.endpoint_url(url);
    }
    let credentials = Credentials::new(
        s3_config.access_key().to_string(),
        s3_config.secret_key().to_string(),
        None,
        None,
        "CustomS3Credentials",
    );
    config_loader = config_loader.credentials_provider(credentials);
    let config = config_loader.load().await;
    let client = Client::new(&config);
    Ok(AwsS3Client::new(client, s3_config.bucket().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BucketConfig;

    #[tokio::test]
    async fn test_create_aws_s3_client_from_config() {
        let config = BucketConfig::builder()
            .bucket("test-bucket")
            .region("us-east-1")
            .access_key("key")
            .secret_key("secret")
            .endpoint_url("aws")
            .build();
        let client = create_aws_s3_client(&config)
            .await
            .expect("failed to create S3 client");
        assert_eq!(client.bucket, "test-bucket");
    }
}

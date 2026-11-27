use aws_sdk_s3::{
    config::Credentials,
    primitives::ByteStream,
    {Client, config::Region},
};
use aws_smithy_types::error::display::DisplayErrorContext;
use image_bucket_core::{BucketConfig, Error, Result};
use std::error::Error as StdError;
use std::future::Future;
use std::time::Duration;

fn s3_err<E: StdError + 'static>(e: E) -> Error {
    Error::S3Error(DisplayErrorContext(e).to_string())
}

const MAX_ATTEMPTS: u32 = 5;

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
        with_retries("upload", || async {
            let body = ByteStream::from(data.clone());
            self.client
                .put_object()
                .bucket(&self.bucket)
                .key(key)
                .body(body)
                .send()
                .await
                .map(|_| ())
                .map_err(s3_err)
        })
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
        match with_retries("check object", || async {
            self.client
                .head_object()
                .bucket(&self.bucket)
                .key(key)
                .send()
                .await
                .map(|_| true)
                .map_err(s3_err)
        })
        .await
        {
            Ok(_) => Ok(true),
            Err(e) => {
                if e.to_string().contains("NotFound") {
                    Ok(false)
                } else {
                    Err(e)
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
        match with_retries("download object", || async {
            let output = self
                .client
                .get_object()
                .bucket(&self.bucket)
                .key(key)
                .send()
                .await
                .map_err(s3_err)?;
            let data = output
                .body
                .collect()
                .await
                .map_err(|e| Error::S3Error(DisplayErrorContext(e).to_string()))?;
            Ok::<Vec<u8>, Error>(data.into_bytes().to_vec())
        })
        .await
        {
            Ok(data) => Ok(Some(data)),
            Err(e) => {
                let missing = e.to_string().contains("NoSuchKey");
                if missing { Ok(None) } else { Err(e) }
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
        with_retries("delete object", || async {
            self.client
                .delete_object()
                .bucket(&self.bucket)
                .key(key)
                .send()
                .await
                .map(|_| ())
                .map_err(s3_err)
        })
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
        let mut keys = Vec::new();
        let mut continuation_token: Option<String> = None;

        loop {
            let token = continuation_token.clone();
            let result = with_retries("list objects", || {
                let token = token.clone();
                async move {
                    let mut req = self
                        .client
                        .list_objects_v2()
                        .bucket(&self.bucket)
                        .prefix(prefix);
                    if let Some(t) = token {
                        req = req.continuation_token(t);
                    }
                    req.send().await.map_err(s3_err)
                }
            })
            .await?;

            keys.extend(
                result
                    .contents()
                    .iter()
                    .filter_map(|obj| obj.key().map(std::string::ToString::to_string)),
            );

            if result.is_truncated() == Some(true) {
                continuation_token = result.next_continuation_token().map(str::to_string);
                if continuation_token.is_none() {
                    break;
                }
            } else {
                break;
            }
        }

        Ok(keys)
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

async fn with_retries<T, F, Fut>(operation: &str, mut action: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T>>,
{
    let mut last_error = None;

    for attempt in 1..=MAX_ATTEMPTS {
        match action().await {
            Ok(value) => return Ok(value),
            Err(error) if attempt < MAX_ATTEMPTS && is_transient(&error) => {
                let delay = Duration::from_millis(250 * 2_u64.pow(attempt - 1));
                eprintln!(
                    "S3 {operation} failed (attempt {attempt}/{MAX_ATTEMPTS}); retrying in {}ms: {error}",
                    delay.as_millis()
                );
                tokio::time::sleep(delay).await;
                last_error = Some(error);
            }
            Err(error) => return Err(error),
        }
    }

    Err(last_error.expect("retry loop always records its final transient error"))
}

fn is_transient(error: &Error) -> bool {
    let message = error.to_string().to_ascii_lowercase();
    [
        "connection reset",
        "connection closed",
        "connection refused",
        "timed out",
        "timeout",
        "dispatch failure",
        "service unavailable",
        "internal server error",
        "slowdown",
        "status code: 500",
        "status code: 502",
        "status code: 503",
        "status code: 504",
    ]
    .iter()
    .any(|pattern| message.contains(pattern))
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
    use image_bucket_core::BucketConfig;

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

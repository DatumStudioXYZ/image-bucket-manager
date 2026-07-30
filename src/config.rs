use std::marker::PhantomData;

/// S3 configuration for the uploader.
/// All fields are required and stored privately.
///
/// The `endpoint_url` field is optional and defaults to `"aws"`,
/// which indicates that AWS defaults should be used.
#[derive(Debug, Clone)]
pub struct BucketConfig {
    bucket: String,
    region: String,
    access_key: String,
    secret_key: String,
    endpoint_url: Option<String>,
}

impl BucketConfig {
    /// Returns the bucket name.
    pub fn bucket(&self) -> &str {
        &self.bucket
    }
    /// Returns the region.
    pub fn region(&self) -> &str {
        &self.region
    }
    /// Returns the access key.
    pub fn access_key(&self) -> &str {
        &self.access_key
    }
    /// Returns the secret key.
    pub fn secret_key(&self) -> &str {
        &self.secret_key
    }
    /// Returns the endpoint URL if set.
    /// If the value is `"aws"`, the AWS defaults are used.
    pub fn endpoint_url(&self) -> Option<&String> {
        self.endpoint_url.as_ref()
    }
}

/// Marker types for typestate tracking.
pub struct Unset;
pub struct Set;

// Implement Default for Unset to satisfy the builder's needs
impl Default for Unset {
    fn default() -> Self {
        Unset
    }
}

/// Builder for `S3Config`.
/// Three type parameters track whether the required fields have been set:
/// - Bucket: whether the bucket is provided
/// - AccessKey: whether the access key is provided
/// - SecretKey: whether the secret key is provided
#[derive(Default)]
pub struct S3ConfigBuilder<Bucket, AccessKey, SecretKey> {
    bucket: Option<String>,
    region: Option<String>,
    access_key: Option<String>,
    secret_key: Option<String>,
    endpoint_url: Option<String>,
    // PhantomData to associate the typestate parameters.
    marker: PhantomData<(Bucket, AccessKey, SecretKey)>,
}

impl BucketConfig {
    /// Returns a new builder for constructing an `S3Config`.
    pub fn builder() -> S3ConfigBuilder<Unset, Unset, Unset> {
        S3ConfigBuilder {
            bucket: None,
            region: None,
            access_key: None,
            secret_key: None,
            endpoint_url: None,
            marker: PhantomData,
        }
    }
}

// Transition the "bucket" state from Unset to Set.
impl<AccessKey, SecretKey> S3ConfigBuilder<Unset, AccessKey, SecretKey> {
    /// Sets the bucket name.
    pub fn bucket(self, bucket: impl Into<String>) -> S3ConfigBuilder<Set, AccessKey, SecretKey> {
        S3ConfigBuilder {
            bucket: Some(bucket.into()),
            region: self.region,
            access_key: self.access_key,
            secret_key: self.secret_key,
            endpoint_url: self.endpoint_url,
            marker: PhantomData,
        }
    }
}

// Transition the "access_key" state from Unset to Set.
impl<Bucket, SecretKey> S3ConfigBuilder<Bucket, Unset, SecretKey> {
    /// Sets the access key.
    pub fn access_key(
        self,
        access_key: impl Into<String>,
    ) -> S3ConfigBuilder<Bucket, Set, SecretKey> {
        S3ConfigBuilder {
            bucket: self.bucket,
            region: self.region,
            access_key: Some(access_key.into()),
            secret_key: self.secret_key,
            endpoint_url: self.endpoint_url,
            marker: PhantomData,
        }
    }
}

// Transition the "secret_key" state from Unset to Set.
impl<Bucket, AccessKey> S3ConfigBuilder<Bucket, AccessKey, Unset> {
    /// Sets the secret key.
    pub fn secret_key(
        self,
        secret_key: impl Into<String>,
    ) -> S3ConfigBuilder<Bucket, AccessKey, Set> {
        S3ConfigBuilder {
            bucket: self.bucket,
            region: self.region,
            access_key: self.access_key,
            secret_key: Some(secret_key.into()),
            endpoint_url: self.endpoint_url,
            marker: PhantomData,
        }
    }
}

// Methods that don't affect the required-state tracking can be implemented for any state.
impl<Bucket, AccessKey, SecretKey> S3ConfigBuilder<Bucket, AccessKey, SecretKey> {
    /// Sets the region (defaults to "us-east-1" if not provided).
    pub fn region(mut self, region: impl Into<String>) -> Self {
        self.region = Some(region.into());
        self
    }

    /// Sets a custom endpoint URL (defaults to "aws" if not provided).
    pub fn endpoint_url(mut self, endpoint_url: impl Into<String>) -> Self {
        self.endpoint_url = Some(endpoint_url.into());
        self
    }
}

// The build() method is only available if all required fields are Set.
impl S3ConfigBuilder<Set, Set, Set> {
    /// Builds the `S3Config`. Since this impl exists only when all required fields are provided,
    /// the call to build() will only compile if `bucket`, `access_key`, and `secret_key` are set.
    pub fn build(self) -> BucketConfig {
        BucketConfig {
            bucket: self.bucket.expect("Bucket is guaranteed to be set"),
            region: self.region.unwrap_or_else(|| "us-east-1".to_string()),
            access_key: self.access_key.expect("Access key is guaranteed to be set"),
            secret_key: self.secret_key.expect("Secret key is guaranteed to be set"),
            endpoint_url: Some(self.endpoint_url.unwrap_or("aws".to_string())),
        }
    }
}

/// Builder for default sizes.
/// Allows you to fluently add sizes and then build a vector of `(label, target_width)` tuples.
#[derive(Default)]
pub struct DefaultSizesBuilder {
    sizes: Vec<(String, u32)>,
}

impl DefaultSizesBuilder {
    /// Creates a new `DefaultSizesBuilder`.
    pub fn new() -> Self {
        Self::default()
    }
    /// Adds a size with the given label and target width.
    pub fn add_size(mut self, label: impl Into<String>, width: u32) -> Self {
        self.sizes.push((label.into(), width));
        self
    }
    /// Builds and returns the vector of default sizes.
    pub fn build(self) -> Vec<(String, u32)> {
        self.sizes
    }
}

/// Override policy for handling existing files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverridePolicy {
    /// Remove existing files and update the record.
    Existing,
    /// Do not override existing files.
    None,
}

impl Default for OverridePolicy {
    fn default() -> Self {
        OverridePolicy::None
    }
}

/// A record in the `picture.yml` file.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_sizes_builder() {
        let sizes = DefaultSizesBuilder::new()
            .add_size("large", 1920)
            .add_size("medium", 1280)
            .build();
        assert_eq!(sizes.len(), 2);
        assert_eq!(sizes[0], ("large".to_string(), 1920));
    }

    #[test]
    fn test_s3config_builder_minimal() {
        // Test with just the required fields
        let config = BucketConfig::builder()
            .bucket("my-bucket")
            .access_key("access123")
            .secret_key("secret456")
            .build();

        assert_eq!(config.bucket(), "my-bucket");
        assert_eq!(config.region(), "us-east-1"); // default region
        assert_eq!(config.access_key(), "access123");
        assert_eq!(config.secret_key(), "secret456");
        assert_eq!(config.endpoint_url(), Some(&"aws".to_string())); // default endpoint
    }

    #[test]
    fn test_s3config_builder_full() {
        // Test with all fields including optional ones
        let config = BucketConfig::builder()
            .bucket("my-bucket")
            .region("eu-west-1")
            .access_key("access123")
            .secret_key("secret456")
            .endpoint_url("https://custom-endpoint.com")
            .build();

        assert_eq!(config.bucket(), "my-bucket");
        assert_eq!(config.region(), "eu-west-1");
        assert_eq!(config.access_key(), "access123");
        assert_eq!(config.secret_key(), "secret456");
        assert_eq!(
            config.endpoint_url(),
            Some(&"https://custom-endpoint.com".to_string())
        );
    }
}

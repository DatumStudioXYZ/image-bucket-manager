use std::marker::PhantomData;
use std::path::PathBuf;

use crate::config_file::FileConfig;

/// Configuration for connecting to an S3-compatible bucket.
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
    #[must_use]
    pub fn bucket(&self) -> &str {
        &self.bucket
    }
    /// Returns the region.
    #[must_use]
    pub fn region(&self) -> &str {
        &self.region
    }
    /// Returns the access key.
    #[must_use]
    pub fn access_key(&self) -> &str {
        &self.access_key
    }
    /// Returns the secret key.
    #[must_use]
    pub fn secret_key(&self) -> &str {
        &self.secret_key
    }
    /// Returns the endpoint URL if set.
    /// If the value is `"aws"`, the AWS defaults are used.
    #[must_use]
    pub const fn endpoint_url(&self) -> Option<&String> {
        self.endpoint_url.as_ref()
    }
}

/// Marker types for typestate tracking.
pub struct Unset;
pub struct Set;

// Implement Default for Unset to satisfy the builder's needs
impl Default for Unset {
    fn default() -> Self {
        Self
    }
}

/// Typestate builder for `BucketConfig`.
/// Three type parameters track whether the required fields have been set:
/// - Bucket: whether the bucket is provided
/// - `AccessKey`: whether the access key is provided
/// - `SecretKey`: whether the secret key is provided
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
    /// Returns a new builder for constructing a `BucketConfig`.
    #[must_use]
    pub const fn builder() -> S3ConfigBuilder<Unset, Unset, Unset> {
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
    /// Builds the `BucketConfig`. Since this impl exists only when all required fields are provided,
    /// the call to `build()` will only compile if `bucket`, `access_key`, and `secret_key` are set.
    pub fn build(self) -> BucketConfig {
        BucketConfig {
            bucket: self.bucket.expect("Bucket is guaranteed to be set"),
            region: self.region.unwrap_or_else(|| "us-east-1".to_string()),
            access_key: self.access_key.expect("Access key is guaranteed to be set"),
            secret_key: self.secret_key.expect("Secret key is guaranteed to be set"),
            endpoint_url: Some(self.endpoint_url.unwrap_or_else(|| "aws".to_string())),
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
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Adds a size with the given label and target width.
    #[must_use]
    pub fn add_size(mut self, label: impl Into<String>, width: u32) -> Self {
        self.sizes.push((label.into(), width));
        self
    }
    /// Builds and returns the vector of default sizes.
    #[must_use]
    pub fn build(self) -> Vec<(String, u32)> {
        self.sizes
    }
}

/// Override policy for handling existing files.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum OverridePolicy {
    /// Remove existing files and update the record.
    Existing,
    /// Do not override existing files.
    #[default]
    None,
}

/// CLI overrides that take highest priority when merging config sources.
#[derive(Debug, Default)]
pub struct CliOverrides {
    pub bucket: Option<String>,
    pub access_key: Option<String>,
    pub secret_key: Option<String>,
    pub region: Option<String>,
    pub endpoint: Option<String>,
    pub working_dir: Option<PathBuf>,
}

/// Environment variables that serve as the base config source.
#[derive(Debug, Default)]
pub struct EnvVars {
    pub bucket: Option<String>,
    pub access_key: Option<String>,
    pub secret_key: Option<String>,
    pub region: Option<String>,
    pub endpoint: Option<String>,
}

impl EnvVars {
    /// Populate env vars from the process environment.
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            bucket: std::env::var("IMAGE_BUCKET").ok(),
            access_key: std::env::var("AWS_ACCESS_KEY_ID").ok(),
            secret_key: std::env::var("AWS_SECRET_ACCESS_KEY").ok(),
            region: std::env::var("AWS_REGION").ok(),
            endpoint: std::env::var("S3_ENDPOINT").ok(),
        }
    }
}

/// AI provider selection.
#[derive(Debug, Clone)]
pub enum AiProvider {
    OpenAI,
    Gemini,
}

/// Resolved AI settings after merging config sources.
#[derive(Debug, Clone)]
pub struct AiSettings {
    pub provider: AiProvider,
    pub api_key: String,
    pub remove_sensitive: bool,
    pub keywords: Vec<String>,
    pub describe: bool,
}

/// Fully resolved configuration that merges CLI, file, and env sources.
#[derive(Debug, Clone)]
pub struct ResolvedConfig {
    pub bucket: String,
    pub access_key: String,
    pub secret_key: String,
    pub region: String,
    pub endpoint: String,
    pub working_dir: PathBuf,
    pub sizes: Vec<(String, u32)>,
    pub ai: Option<AiSettings>,
}

impl ResolvedConfig {
    /// Validate that required S3 settings (`bucket`, `access_key`, `secret_key`) are present.
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::ConfigError`] listing any missing fields.
    pub fn validate_s3(&self) -> crate::Result<()> {
        let mut missing = Vec::new();
        if self.bucket.trim().is_empty() {
            missing.push("bucket (IMAGE_BUCKET or .im.toml)");
        }
        if self.access_key.trim().is_empty() {
            missing.push("access_key (AWS_ACCESS_KEY_ID)");
        }
        if self.secret_key.trim().is_empty() {
            missing.push("secret_key (AWS_SECRET_ACCESS_KEY)");
        }
        if missing.is_empty() {
            Ok(())
        } else {
            Err(crate::Error::ConfigError(format!(
                "Missing required S3 configuration: {}. Run `im init` or pass CLI flags / environment variables.",
                missing.join(", ")
            )))
        }
    }

    /// Convert to a `BucketConfig` for creating an S3 client.
    #[must_use]
    pub fn to_bucket_config(&self) -> BucketConfig {
        BucketConfig::builder()
            .bucket(&self.bucket)
            .access_key(&self.access_key)
            .secret_key(&self.secret_key)
            .region(&self.region)
            .endpoint_url(&self.endpoint)
            .build()
    }
}

/// Merge CLI overrides, file config, and env vars into a single `ResolvedConfig`.
/// Priority: CLI > file > env > defaults
#[must_use]
pub fn resolve_config(
    cli: &CliOverrides,
    file: Option<&FileConfig>,
    env: &EnvVars,
) -> ResolvedConfig {
    ResolvedConfig {
        bucket: cli
            .bucket
            .clone()
            .or_else(|| file.and_then(|f| f.bucket.clone()))
            .or_else(|| env.bucket.clone())
            .unwrap_or_default(),
        access_key: cli
            .access_key
            .clone()
            .or_else(|| env.access_key.clone())
            .unwrap_or_default(),
        secret_key: cli
            .secret_key
            .clone()
            .or_else(|| env.secret_key.clone())
            .unwrap_or_default(),
        region: cli
            .region
            .clone()
            .or_else(|| file.and_then(|f| f.region.clone()))
            .or_else(|| env.region.clone())
            .unwrap_or_else(|| "us-east-1".to_string()),
        endpoint: cli
            .endpoint
            .clone()
            .or_else(|| file.and_then(|f| f.endpoint.clone()))
            .or_else(|| env.endpoint.clone())
            .unwrap_or_else(|| "aws".to_string()),
        working_dir: cli
            .working_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from(".images")),
        sizes: file.and_then(|f| f.sizes.as_ref()).map_or_else(
            || vec![("large".to_string(), 1024), ("medium".to_string(), 512)],
            |entries| entries.iter().map(|e| (e.label.clone(), e.width)).collect(),
        ),
        ai: file.and_then(|f| f.ai.as_ref()).map(|ai| {
            let provider = match ai.provider.as_deref() {
                Some("gemini") => AiProvider::Gemini,
                _ => AiProvider::OpenAI,
            };
            AiSettings {
                provider,
                api_key: ai.api_key.clone().unwrap_or_default(),
                remove_sensitive: ai.remove_sensitive.unwrap_or(false),
                keywords: ai.keywords.clone().unwrap_or_default(),
                describe: ai.describe.unwrap_or(false),
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config_file::{AiConfig, SizeEntry};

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

    #[test]
    fn test_cli_overrides_env() {
        let cli = CliOverrides {
            bucket: Some("cli-bucket".into()),
            access_key: Some("cli-key".into()),
            secret_key: None,
            region: None,
            endpoint: None,
            working_dir: None,
        };
        let env = EnvVars {
            bucket: Some("env-bucket".into()),
            access_key: Some("env-key".into()),
            secret_key: Some("env-secret".into()),
            region: Some("env-region".into()),
            endpoint: None,
        };
        let resolved = resolve_config(&cli, None, &env);
        assert_eq!(resolved.bucket, "cli-bucket");
        assert_eq!(resolved.access_key, "cli-key");
        assert_eq!(resolved.secret_key, "env-secret");
        assert_eq!(resolved.region, "env-region");
        assert_eq!(resolved.endpoint, "aws");
    }

    #[test]
    fn test_file_overrides_env() {
        let cli = CliOverrides::default();
        let file = Some(FileConfig {
            bucket: Some("file-bucket".into()),
            region: Some("file-region".into()),
            endpoint: None,
            sizes: None,
            ai: None,
        });
        let env = EnvVars {
            bucket: Some("env-bucket".into()),
            access_key: Some("env-key".into()),
            secret_key: Some("env-secret".into()),
            region: Some("env-region".into()),
            endpoint: None,
        };
        let resolved = resolve_config(&cli, file.as_ref(), &env);
        assert_eq!(resolved.bucket, "file-bucket");
        assert_eq!(resolved.access_key, "env-key");
        assert_eq!(resolved.region, "file-region");
    }

    #[test]
    fn test_defaults_when_nothing_set() {
        let cli = CliOverrides::default();
        let env = EnvVars::default();
        let resolved = resolve_config(&cli, None, &env);
        assert_eq!(resolved.bucket, "");
        assert_eq!(resolved.access_key, "");
        assert_eq!(resolved.secret_key, "");
        assert_eq!(resolved.region, "us-east-1");
        assert_eq!(resolved.endpoint, "aws");
        assert_eq!(resolved.working_dir, PathBuf::from(".images"));
        assert_eq!(
            resolved.sizes,
            vec![("large".to_string(), 1024), ("medium".to_string(), 512)]
        );
        assert!(resolved.ai.is_none());
    }

    #[test]
    fn test_to_bucket_config() {
        let resolved = ResolvedConfig {
            bucket: "test-bucket".into(),
            access_key: "test-key".into(),
            secret_key: "test-secret".into(),
            region: "eu-west-1".into(),
            endpoint: "https://custom.com".into(),
            working_dir: PathBuf::from(".images"),
            sizes: vec![],
            ai: None,
        };
        let bucket_config = resolved.to_bucket_config();
        assert_eq!(bucket_config.bucket(), "test-bucket");
        assert_eq!(bucket_config.region(), "eu-west-1");
        assert_eq!(bucket_config.access_key(), "test-key");
        assert_eq!(bucket_config.secret_key(), "test-secret");
        assert_eq!(
            bucket_config.endpoint_url(),
            Some(&"https://custom.com".to_string())
        );
    }

    #[test]
    fn test_resolve_config_with_ai() {
        let file = Some(FileConfig {
            bucket: None,
            region: None,
            endpoint: None,
            sizes: None,
            ai: Some(AiConfig {
                provider: Some("gemini".into()),
                api_key: Some("ai-key".into()),
                remove_sensitive: Some(true),
                keywords: Some(vec!["secret".into()]),
                describe: Some(true),
            }),
        });
        let resolved = resolve_config(&CliOverrides::default(), file.as_ref(), &EnvVars::default());
        let ai = resolved.ai.expect("ai config should be set");
        assert!(matches!(ai.provider, AiProvider::Gemini));
        assert_eq!(ai.api_key, "ai-key");
        assert!(ai.remove_sensitive);
        assert_eq!(ai.keywords, vec!["secret"]);
        assert!(ai.describe);
    }

    #[test]
    fn test_resolve_config_sizes_from_file() {
        let file = Some(FileConfig {
            bucket: None,
            region: None,
            endpoint: None,
            sizes: Some(vec![SizeEntry {
                label: "thumb".into(),
                width: 150,
            }]),
            ai: None,
        });
        let resolved = resolve_config(&CliOverrides::default(), file.as_ref(), &EnvVars::default());
        assert_eq!(resolved.sizes, vec![("thumb".to_string(), 150)]);
    }
}

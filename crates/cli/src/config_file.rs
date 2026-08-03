use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize, Deserialize)]
pub struct FileConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bucket: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sizes: Option<Vec<SizeEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai: Option<AiConfig>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SizeEntry {
    pub label: String,
    pub width: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AiConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remove_sensitive: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keywords: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub describe: Option<bool>,
}

#[must_use]
pub fn find_in_dir(dir: &Path) -> Option<PathBuf> {
    let candidate = dir.join(".im.toml");
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

/// Parse an `.im.toml` config file into a `FileConfig`.
///
/// # Errors
///
/// Returns an error if the file cannot be read or is not valid TOML matching the
/// `FileConfig` schema.
pub fn parse_file(path: &Path) -> crate::errors::Result<FileConfig> {
    let contents = std::fs::read_to_string(path)?;
    let config: FileConfig = toml::from_str(&contents)?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_file_config() {
        let toml_str = r#"
            bucket = "my-bucket"
            region = "us-west-2"
            endpoint = "https://custom.com"

            [[sizes]]
            label = "large"
            width = 1024

            [[sizes]]
            label = "medium"
            width = 512
        "#;
        let config: FileConfig = toml::from_str(toml_str).expect("failed to parse test toml");
        assert_eq!(config.bucket.expect("bucket should be set"), "my-bucket");
        assert_eq!(config.region.expect("region should be set"), "us-west-2");
        assert_eq!(
            config.endpoint.expect("endpoint should be set"),
            "https://custom.com"
        );
        let sizes = config.sizes.expect("sizes should be set");
        assert_eq!(sizes.len(), 2);
        assert_eq!(sizes[0].label, "large");
        assert_eq!(sizes[0].width, 1024);
        assert_eq!(sizes[1].label, "medium");
        assert_eq!(sizes[1].width, 512);
    }

    #[test]
    fn test_parse_ai_config() {
        let toml_str = r#"
            [ai]
            provider = "gemini"
            api_key = "test-key"
            remove_sensitive = true
            keywords = ["Smith", "Jane"]
            describe = true
        "#;
        let config: FileConfig = toml::from_str(toml_str).expect("failed to parse test toml");
        let ai = config.ai.expect("ai config should be set");
        assert_eq!(ai.provider.expect("provider should be set"), "gemini");
        assert_eq!(ai.api_key.expect("api key should be set"), "test-key");
        assert!(ai.remove_sensitive.expect("remove_sensitive should be set"));
        assert_eq!(
            ai.keywords.expect("keywords should be set"),
            vec!["Smith", "Jane"]
        );
        assert!(ai.describe.expect("describe should be set"));
    }

    #[test]
    fn test_find_in_dir_none() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        assert!(find_in_dir(dir.path()).is_none());
    }

    #[test]
    fn test_find_in_dir_found() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let path = dir.path().join(".im.toml");
        std::fs::write(&path, "").expect("failed to write test file");
        assert_eq!(find_in_dir(dir.path()), Some(path));
    }

    #[test]
    fn test_parse_file_roundtrip() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let path = dir.path().join(".im.toml");
        let toml_str = r#"
            bucket = "test-bucket"
            region = "eu-central-1"

            [[sizes]]
            label = "small"
            width = 320
        "#;
        std::fs::write(&path, toml_str).expect("failed to write test file");
        let config = parse_file(&path).expect("failed to parse test config");
        assert_eq!(config.bucket.expect("bucket should be set"), "test-bucket");
        assert_eq!(config.region.expect("region should be set"), "eu-central-1");
        assert!(config.endpoint.is_none());
    }
}

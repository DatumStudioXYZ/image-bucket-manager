use gloo_net::http::Request;
use serde::Deserialize;

const DEFAULT_SIZE: &str = "original";
const DEFAULT_FORMAT: &str = "webp";

#[derive(Clone)]
pub struct ImageClient {
    base_url: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ImageInfo {
    pub key: String,
    pub size: String,
    pub format: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ImageMetadata {
    pub original_hash: String,
    pub images: Vec<ImageInfo>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct CatalogEntry {
    pub base_name: String,
    pub hash: String,
}

impl ImageClient {
    #[must_use]
    pub fn new(base_url: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }

    #[must_use]
    pub fn url(&self, base_name: &str, size: Option<&str>, format: Option<&str>) -> String {
        let s = size.unwrap_or(DEFAULT_SIZE);
        let f = format.unwrap_or(DEFAULT_FORMAT);
        format!("{}/{}-{}.{}", self.base_url, base_name, s, f)
    }

    /// Fetches the JSON metadata for an image.
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the response cannot be
    /// deserialized into [`ImageMetadata`].
    #[allow(clippy::future_not_send)]
    pub async fn metadata(&self, base_name: &str) -> Result<ImageMetadata, String> {
        let url = format!("{}/{}.json", self.base_url, base_name);
        let resp = Request::get(&url).send().await.map_err(|e| e.to_string())?;
        resp.json::<ImageMetadata>()
            .await
            .map_err(|e| e.to_string())
    }

    /// Fetches the image catalog (`picture.yml`).
    ///
    /// # Errors
    ///
    /// Returns an error if the request fails or the YAML cannot be parsed.
    #[allow(clippy::future_not_send)]
    pub async fn catalog(&self) -> Result<Vec<CatalogEntry>, String> {
        let url = format!("{}/picture.yml", self.base_url);
        let resp = Request::get(&url).send().await.map_err(|e| e.to_string())?;
        let text = resp.text().await.map_err(|e| e.to_string())?;
        serde_yaml::from_str(&text).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_url_defaults_and_trailing_slash() {
        let client = ImageClient::new("https://images.example.com///");
        assert_eq!(
            client.url("hero", None, None),
            "https://images.example.com/hero-original.webp"
        );
    }

    #[test]
    fn test_url_custom_size_and_format() {
        let client = ImageClient::new("https://images.example.com");
        assert_eq!(
            client.url("hero", Some("large"), Some("avif")),
            "https://images.example.com/hero-large.avif"
        );
    }
}

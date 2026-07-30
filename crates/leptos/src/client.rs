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
    pub fn new(base_url: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }

    pub fn url(&self, base_name: &str, size: Option<&str>, format: Option<&str>) -> String {
        let s = size.unwrap_or(DEFAULT_SIZE);
        let f = format.unwrap_or(DEFAULT_FORMAT);
        format!("{}/{}-{}.{}", self.base_url, base_name, s, f)
    }

    pub async fn metadata(&self, base_name: &str) -> Result<ImageMetadata, String> {
        let url = format!("{}/{}.json", self.base_url, base_name);
        let resp = Request::get(&url)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        resp.json::<ImageMetadata>()
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn catalog(&self) -> Result<Vec<CatalogEntry>, String> {
        let url = format!("{}/picture.yml", self.base_url);
        let resp = Request::get(&url)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let text = resp.text().await.map_err(|e| e.to_string())?;
        serde_yaml::from_str(&text).map_err(|e| e.to_string())
    }
}

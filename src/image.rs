use serde::Serialize;

/// Details for an individual uploaded image variant.
#[derive(Serialize, Debug)]
pub struct ImageDetail {
    /// The S3 object key for the image.
    pub key: String,
    /// The size label (e.g. "original", "large", etc.).
    pub size: String,
    /// The image format (e.g. "avif", "webp").
    pub format: String,
}

/// Payload returned after uploading image variants.
#[derive(Serialize, Debug)]
pub struct UploadPayload {
    pub original_hash: String,
    pub images: Vec<ImageDetail>,
}

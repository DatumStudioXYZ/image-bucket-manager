use serde::Serialize;

/// Details for an individual uploaded image variant.
#[derive(Serialize, Debug)]
pub struct ImageDetail<'a> {
    /// The S3 object key for the image.
    pub key: &'a str,
    /// The size label (e.g. "original", "large", etc.).
    pub size: &'a str,
    /// The image format (e.g. "avif", "webp").
    pub format: &'a str,
    /// bytes of the image
    bytes: &'a [u8],
}

#[derive(Serialize, Debug)]
pub struct Image<'a> {
    hash: &'a [u8],
    images: Vec<ImageDetail<'a>>,
}

//! S3-compatible bucket client, image variant uploading, metadata management,
//! and wiki-link extraction.

#![allow(clippy::multiple_crate_versions)]

pub mod bucket_client;
pub mod extract;
pub mod metadata;
pub mod uploader;

pub use bucket_client::{AwsS3Client, BucketClient, create_aws_s3_client};
pub use extract::{
    BINARY_EXTENSIONS, ExtractSummary, TEXT_EXTENSIONS, WikiLink, collect_text_files,
    download_wiki_images, parse_wiki_links,
};
pub use metadata::{
    PictureRecord, remove_from_picture_yaml, update_picture_yaml, update_picture_yaml_batch,
    upload_json_metadata,
};
pub use uploader::{delete_image, upload_image_variants, upload_image_variants_without_catalog};

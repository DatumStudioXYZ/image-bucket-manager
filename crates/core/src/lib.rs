//! Core configuration, folder lifecycle, error types, and shared models for
//! `image-bucket-manager`.

#![allow(clippy::multiple_crate_versions)]

pub mod config;
pub mod config_file;
pub mod errors;
pub mod folder;
pub mod image;

pub use config::{
    AiProvider, AiSettings, BucketConfig, CliOverrides, DefaultSizesBuilder, EnvVars,
    OverridePolicy, ResolvedConfig, S3ConfigBuilder, Set, Unset, resolve_config,
};
pub use config_file::{AiConfig, FileConfig, SizeEntry, find_in_dir, parse_file};
pub use errors::{Error, Result};
pub use folder::{
    DEFAULT_DIR, FAILED_DIR, IMAGE_EXTENSIONS, ImageEntry, ImageFolder, PROCESSED_DIR,
    is_image_file,
};
pub use image::{ImageDetail, UploadPayload};

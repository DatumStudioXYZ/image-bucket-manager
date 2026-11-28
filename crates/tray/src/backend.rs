use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use image_bucket_core::{
    BucketConfig, CliOverrides, EnvVars, ImageDetail, UploadPayload, find_in_dir, parse_file,
    resolve_config,
};
use image_bucket_svg::{RunOpts, process_with_opts};
use image_bucket_transcoder::{DynamicImage, resize_image, to_avif, to_webp};
use image_bucket_uploader::{AwsS3Client, BucketClient, PictureRecord, create_aws_s3_client};

use crate::model::{
    AssetOriginal, AssetSprite, AssetVariant, BucketAssets, BucketProfile, FileKind,
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Dyn-compatible storage client interface backed by `AwsS3Client` in production
/// and `InMemoryStorageClient` in QAT integration tests.
pub trait StorageClient: Send + Sync {
    fn upload<'a>(&'a self, key: &'a str, data: Vec<u8>) -> BoxFuture<'a, Result<(), String>>;
    fn get_object<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>, String>>;
    fn list_objects<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<String>, String>>;
    fn bucket(&self) -> &str;
}

impl StorageClient for AwsS3Client {
    fn upload<'a>(&'a self, key: &'a str, data: Vec<u8>) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            BucketClient::upload(self, key, data)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn get_object<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>, String>> {
        Box::pin(async move {
            BucketClient::get_object(self, key)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn list_objects<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<String>, String>> {
        Box::pin(async move {
            BucketClient::list_objects(self, prefix)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn bucket(&self) -> &str {
        BucketClient::bucket(self)
    }
}

/// Factory for creating a `StorageClient` for a given `BucketProfile`.
pub trait BucketBackend: Send + Sync {
    fn client_for<'a>(
        &'a self,
        profile: &'a BucketProfile,
    ) -> BoxFuture<'a, Result<Arc<dyn StorageClient>, String>>;
}

/// Production backend using `image_bucket_uploader::create_aws_s3_client`.
#[derive(Default)]
pub struct AwsBucketBackend;

impl BucketBackend for AwsBucketBackend {
    fn client_for<'a>(
        &'a self,
        profile: &'a BucketProfile,
    ) -> BoxFuture<'a, Result<Arc<dyn StorageClient>, String>> {
        Box::pin(async move {
            if profile.bucket_name.trim().is_empty() {
                return Err("Bucket name is empty".into());
            }
            if profile.access_key_id.trim().is_empty() || profile.secret_key.trim().is_empty() {
                return Err("Access key ID and secret key are required".into());
            }
            let config = build_bucket_config(profile);
            let client = create_aws_s3_client(&config)
                .await
                .map_err(|e| e.to_string())?;
            Ok(Arc::new(client) as Arc<dyn StorageClient>)
        })
    }
}

pub fn build_bucket_config(profile: &BucketProfile) -> BucketConfig {
    let mut builder = BucketConfig::builder()
        .bucket(profile.bucket_name.clone())
        .access_key(profile.access_key_id.clone())
        .secret_key(profile.secret_key.clone())
        .region(if profile.region.trim().is_empty() {
            "us-east-1".to_string()
        } else {
            profile.region.clone()
        });
    if let Some(ep) = &profile.endpoint {
        if !ep.trim().is_empty() {
            builder = builder.endpoint_url(ep.clone());
        }
    }
    builder.build()
}

/// In-memory S3-compatible backend for QAT integration tests.
/// Supports real object storage, prefix listing, and fault injection.
#[derive(Default, Clone)]
pub struct InMemoryBucketBackend {
    buckets: Arc<Mutex<HashMap<String, BTreeMap<String, Vec<u8>>>>>,
    fail_once_upload_keys: Arc<Mutex<HashSet<String>>>,
    fail_list_buckets: Arc<Mutex<HashSet<String>>>,
}

impl InMemoryBucketBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn fail_upload_once(&self, key: impl Into<String>) {
        self.fail_once_upload_keys
            .lock()
            .unwrap()
            .insert(key.into());
    }

    pub fn set_list_failure(&self, bucket: impl Into<String>, fail: bool) {
        let mut guard = self.fail_list_buckets.lock().unwrap();
        if fail {
            guard.insert(bucket.into());
        } else {
            guard.remove(&bucket.into());
        }
    }

    pub fn get_stored_object(&self, bucket: &str, key: &str) -> Option<Vec<u8>> {
        self.buckets
            .lock()
            .unwrap()
            .get(bucket)
            .and_then(|b| b.get(key))
            .cloned()
    }

    pub fn list_stored_keys(&self, bucket: &str) -> Vec<String> {
        self.buckets
            .lock()
            .unwrap()
            .get(bucket)
            .map(|b| b.keys().cloned().collect())
            .unwrap_or_default()
    }
}

struct InMemoryStorageClient {
    bucket: String,
    buckets: Arc<Mutex<HashMap<String, BTreeMap<String, Vec<u8>>>>>,
    fail_once_upload_keys: Arc<Mutex<HashSet<String>>>,
    fail_list_buckets: Arc<Mutex<HashSet<String>>>,
}

impl StorageClient for InMemoryStorageClient {
    fn upload<'a>(&'a self, key: &'a str, data: Vec<u8>) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            if self.fail_once_upload_keys.lock().unwrap().remove(key) {
                return Err(format!("Injected upload failure for {key}"));
            }
            self.buckets
                .lock()
                .unwrap()
                .entry(self.bucket.clone())
                .or_default()
                .insert(key.to_string(), data);
            Ok(())
        })
    }

    fn get_object<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>, String>> {
        Box::pin(async move {
            Ok(self
                .buckets
                .lock()
                .unwrap()
                .get(&self.bucket)
                .and_then(|b| b.get(key))
                .cloned())
        })
    }

    fn list_objects<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<String>, String>> {
        Box::pin(async move {
            if self
                .fail_list_buckets
                .lock()
                .unwrap()
                .contains(&self.bucket)
            {
                return Err(format!("403 AccessDenied listing bucket {}", self.bucket));
            }
            let keys = self
                .buckets
                .lock()
                .unwrap()
                .get(&self.bucket)
                .map(|b| {
                    b.keys()
                        .filter(|k| prefix.is_empty() || k.starts_with(prefix))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            Ok(keys)
        })
    }

    fn bucket(&self) -> &str {
        &self.bucket
    }
}

impl BucketBackend for InMemoryBucketBackend {
    fn client_for<'a>(
        &'a self,
        profile: &'a BucketProfile,
    ) -> BoxFuture<'a, Result<Arc<dyn StorageClient>, String>> {
        Box::pin(async move {
            Ok(Arc::new(InMemoryStorageClient {
                bucket: profile.bucket_name.clone(),
                buckets: self.buckets.clone(),
                fail_once_upload_keys: self.fail_once_upload_keys.clone(),
                fail_list_buckets: self.fail_list_buckets.clone(),
            }) as Arc<dyn StorageClient>)
        })
    }
}

/// Load initial bucket profiles from `.im.toml` / environment variables if configured,
/// falling back to a default placeholder profile so the tray always has a destination.
pub fn load_initial_buckets() -> Vec<BucketProfile> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let file_cfg = find_in_dir(&cwd).and_then(|p| parse_file(&p).ok());
    let env = EnvVars::from_env();
    let resolved = resolve_config(&CliOverrides::default(), file_cfg.as_ref(), &env);
    if !resolved.bucket.is_empty() {
        let endpoint = if resolved.endpoint.is_empty() || resolved.endpoint == "aws" {
            None
        } else {
            Some(resolved.endpoint.clone())
        };
        return vec![BucketProfile {
            id: 1,
            name: format!("{} ({})", resolved.bucket, resolved.region),
            bucket_name: resolved.bucket,
            prefix: None,
            region: resolved.region,
            endpoint,
            access_key_id: resolved.access_key,
            secret_masked: mask_secret(&resolved.secret_key),
            secret_key: resolved.secret_key,
            session_token: None,
            is_default: true,
            last_test: None,
        }];
    }

    vec![BucketProfile {
        id: 1,
        name: "Default Bucket".into(),
        bucket_name: "my-image-bucket".into(),
        prefix: Some("uploads".into()),
        region: "us-east-1".into(),
        endpoint: None,
        access_key_id: String::new(),
        secret_key: String::new(),
        secret_masked: "(not set)".into(),
        session_token: None,
        is_default: true,
        last_test: None,
    }]
}

pub fn mask_secret(secret: &str) -> String {
    if secret.is_empty() {
        "(not set)".into()
    } else {
        "••••••••••••••••".into()
    }
}

/// Resize an image to `target_width` (preserving aspect ratio) and encode as AVIF or WebP.
pub fn encode_derivative(
    img: &DynamicImage,
    target_width: u32,
    format: &str,
) -> Result<Vec<u8>, String> {
    let orig_w = img.width().max(1);
    let orig_h = img.height().max(1);
    let target_h = ((u64::from(orig_h) * u64::from(target_width) + u64::from(orig_w) / 2)
        / u64::from(orig_w))
    .max(1) as u32;

    let resized = resize_image(img, target_width, target_h);
    match format {
        "avif" => to_avif(&resized).map_err(|e| e.to_string()),
        "webp" => to_webp(&resized).map_err(|e| e.to_string()),
        other => Err(format!("Unsupported derivative format: {other}")),
    }
}

/// Build an SVG sprite sheet from a list of local `.svg` file paths using `image-bucket-svg`.
pub fn build_svg_sprite(svg_paths: &[PathBuf]) -> Result<Vec<u8>, String> {
    if svg_paths.is_empty() {
        return Err("No SVG files provided for sprite generation".into());
    }
    let tmp = tempfile::tempdir().map_err(|e| format!("Failed to create temp dir: {e}"))?;
    let input_dir = tmp.path().join("svgs");
    std::fs::create_dir_all(&input_dir)
        .map_err(|e| format!("Failed to create temp svg dir: {e}"))?;

    for (idx, src) in svg_paths.iter().enumerate() {
        let name = src
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("icon-{idx}.svg"));
        std::fs::copy(src, input_dir.join(name))
            .map_err(|e| format!("Failed to copy {}: {e}", src.display()))?;
    }

    let out_file = tmp.path().join("sprite.svg");
    let opts = RunOpts {
        quiet: true,
        ..Default::default()
    };
    process_with_opts(
        input_dir.to_str().ok_or("Invalid temp dir path")?,
        out_file.to_str().ok_or("Invalid output sprite path")?,
        opts,
    )
    .map_err(|e| e.to_string())?;

    std::fs::read(&out_file).map_err(|e| format!("Failed to read generated sprite: {e}"))
}

/// Upload `{base_name}.json` metadata and update `picture.yml` catalog in the bucket.
pub async fn update_catalog_and_metadata(
    client: &dyn StorageClient,
    prefix: Option<&str>,
    base_name: &str,
    original_hash: &str,
    images: Vec<ImageDetail>,
) -> Result<(), String> {
    let payload = UploadPayload {
        original_hash: original_hash.to_string(),
        images,
    };
    let json_bytes = serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?;
    let json_key = join_prefix(prefix, &format!("{base_name}.json"));
    client.upload(&json_key, json_bytes).await?;

    let catalog_key = join_prefix(prefix, "picture.yml");
    let mut records: Vec<PictureRecord> = match client.get_object(&catalog_key).await? {
        Some(bytes) => serde_yaml::from_slice(&bytes).unwrap_or_default(),
        None => Vec::new(),
    };
    if let Some(existing) = records.iter_mut().find(|r| r.base_name == base_name) {
        existing.hash = original_hash.to_string();
    } else {
        records.push(PictureRecord {
            base_name: base_name.to_string(),
            hash: original_hash.to_string(),
        });
    }
    let yaml_bytes = serde_yaml::to_string(&records)
        .map_err(|e| e.to_string())?
        .into_bytes();
    client.upload(&catalog_key, yaml_bytes).await?;
    Ok(())
}

fn join_prefix(prefix: Option<&str>, relative: &str) -> String {
    match prefix {
        Some(p) if !p.trim().is_empty() => format!(
            "{}/{}",
            p.trim().trim_matches('/'),
            relative.trim_start_matches('/')
        ),
        _ => relative.trim_start_matches('/').to_string(),
    }
}

/// Parse S3 object keys into `BucketAssets` (originals with grouped variants + sprites).
pub fn parse_bucket_assets(keys: Vec<String>, prefix: Option<&str>) -> BucketAssets {
    let norm_prefix = prefix
        .map(|p| p.trim().trim_matches('/'))
        .filter(|p| !p.is_empty())
        .map(|p| format!("{p}/"));

    let mut originals_map: BTreeMap<String, AssetOriginal> = BTreeMap::new();
    let mut variants_by_stem: HashMap<String, Vec<AssetVariant>> = HashMap::new();
    let mut sprites: Vec<AssetSprite> = Vec::new();

    for full_key in keys {
        let rel = match &norm_prefix {
            Some(p) => full_key.strip_prefix(p).unwrap_or(&full_key),
            None => full_key.as_str(),
        };

        if rel == "picture.yml" || rel.ends_with(".json") {
            continue;
        }

        if let Some(sprite_name) = rel.strip_prefix("sprites/") {
            if sprite_name.ends_with(".svg") {
                sprites.push(AssetSprite {
                    name: sprite_name.to_string(),
                    key: full_key.clone(),
                    symbol_count: 0,
                    batch_label: sprite_name.trim_end_matches(".svg").to_string(),
                });
            }
            continue;
        }

        if let Some(rest) = rel.strip_prefix("derivatives/") {
            if let Some((stem, file)) = rest.split_once('/') {
                let label = file
                    .strip_prefix(&format!("{stem}-"))
                    .unwrap_or(file)
                    .to_string();
                variants_by_stem
                    .entry(stem.to_string())
                    .or_default()
                    .push(AssetVariant {
                        label,
                        key: full_key.clone(),
                        size_label: "S3".into(),
                    });
            }
            continue;
        }

        let name = rel.strip_prefix("originals/").unwrap_or(rel).to_string();
        if name.is_empty() || name.ends_with('/') {
            continue;
        }
        let path = PathBuf::from(&name);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&name)
            .to_string();
        let kind = FileKind::from_path(&path);

        originals_map.insert(
            stem,
            AssetOriginal {
                name,
                kind,
                key: full_key,
                size_label: "In bucket".into(),
                variants: Vec::new(),
            },
        );
    }

    let mut originals: Vec<AssetOriginal> = originals_map
        .into_iter()
        .map(|(stem, mut orig)| {
            if let Some(vars) = variants_by_stem.remove(&stem) {
                orig.variants = vars;
            }
            orig
        })
        .collect();

    // Sort newest/alphabetical deterministically
    originals.sort_by(|a, b| a.name.cmp(&b.name));
    sprites.sort_by(|a, b| a.name.cmp(&b.name));

    BucketAssets {
        originals,
        sprites,
        load_error: None,
    }
}

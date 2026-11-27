use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use image_uploader::{BucketClient, OverridePolicy, upload_image_variants};

struct MockBucketClient {
    bucket: String,
    objects: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl MockBucketClient {
    fn new(bucket: &str) -> Self {
        Self {
            bucket: bucket.to_string(),
            objects: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl BucketClient for MockBucketClient {
    async fn upload(&self, key: &str, data: Vec<u8>) -> image_uploader::Result<()> {
        self.objects
            .lock()
            .expect("mock object lock poisoned")
            .insert(key.to_string(), data);
        Ok(())
    }

    async fn object_exists(&self, key: &str) -> image_uploader::Result<bool> {
        Ok(self
            .objects
            .lock()
            .expect("mock object lock poisoned")
            .contains_key(key))
    }

    async fn get_object(&self, key: &str) -> image_uploader::Result<Option<Vec<u8>>> {
        Ok(self
            .objects
            .lock()
            .expect("mock object lock poisoned")
            .get(key)
            .cloned())
    }

    async fn delete_object(&self, key: &str) -> image_uploader::Result<()> {
        self.objects
            .lock()
            .expect("mock object lock poisoned")
            .remove(key);
        Ok(())
    }

    async fn list_objects(&self, prefix: &str) -> image_uploader::Result<Vec<String>> {
        let mut keys: Vec<String> = self
            .objects
            .lock()
            .expect("mock object lock poisoned")
            .keys()
            .filter(|k| k.starts_with(prefix))
            .cloned()
            .collect();
        keys.sort();
        Ok(keys)
    }

    fn bucket(&self) -> &str {
        &self.bucket
    }
}

fn create_test_image(path: &Path) {
    let mut img = image::RgbImage::new(100, 100);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        *pixel = image::Rgb([
            u8::try_from(x).expect("test image width fits in u8"),
            u8::try_from(y).expect("test image height fits in u8"),
            128,
        ]);
    }
    img.save(path).expect("failed to save test image");
}

#[tokio::test]
async fn test_basic_upload() {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let img_path = dir.path().join("test.png");
    create_test_image(&img_path);

    let client = MockBucketClient::new("test-bucket");
    let payload = upload_image_variants(&img_path, &client, &[("medium", 80)], None)
        .await
        .expect("upload should succeed");

    assert_eq!(payload.original_hash.len(), 10);
    assert_eq!(payload.images.len(), 4);

    let objects = client.objects.lock().expect("mock object lock poisoned");

    assert!(objects.contains_key("test-original.avif"));
    assert!(objects.contains_key("test-original.webp"));
    assert!(objects.contains_key("test-medium.avif"));
    assert!(objects.contains_key("test-medium.webp"));

    assert!(objects.contains_key("test.json"));
    assert!(objects.contains_key("picture.yml"));

    let yaml_content = String::from_utf8_lossy(
        objects
            .get("picture.yml")
            .expect("picture.yml should exist"),
    );
    assert!(yaml_content.contains("test"));
    assert!(yaml_content.contains(&payload.original_hash));
    drop(objects);
}

#[tokio::test]
async fn test_skips_larger_sizes() {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let img_path = dir.path().join("test.png");
    create_test_image(&img_path);

    let client = MockBucketClient::new("test-bucket");
    let payload = upload_image_variants(
        &img_path,
        &client,
        &[("medium", 80), ("large", 200), ("huge", 500)],
        None,
    )
    .await
    .expect("upload should succeed");

    assert_eq!(payload.images.len(), 4);

    let objects = client.objects.lock().expect("mock object lock poisoned");
    assert!(objects.contains_key("test-original.avif"));
    assert!(objects.contains_key("test-medium.avif"));
    assert!(!objects.contains_key("test-large.avif"));
    assert!(!objects.contains_key("test-huge.avif"));
    drop(objects);
}

#[tokio::test]
async fn test_override_none_errors_on_existing() {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let img_path = dir.path().join("test.png");
    create_test_image(&img_path);

    let client = MockBucketClient::new("test-bucket");
    client
        .objects
        .lock()
        .expect("mock object lock poisoned")
        .insert("test.json".to_string(), vec![]);

    let result = upload_image_variants(
        &img_path,
        &client,
        &[("medium", 80)],
        Some(OverridePolicy::None),
    )
    .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn test_override_existing_replaces() {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let img_path = dir.path().join("test.png");
    create_test_image(&img_path);

    let client = MockBucketClient::new("test-bucket");

    client
        .objects
        .lock()
        .expect("mock object lock poisoned")
        .insert("test-original.avif".to_string(), vec![1, 2, 3]);
    client
        .objects
        .lock()
        .expect("mock object lock poisoned")
        .insert("test.json".to_string(), vec![4, 5, 6]);

    upload_image_variants(
        &img_path,
        &client,
        &[("medium", 80)],
        Some(OverridePolicy::Existing),
    )
    .await
    .expect("upload should succeed");

    let objects = client.objects.lock().expect("mock object lock poisoned");
    assert_ne!(
        objects
            .get("test-original.avif")
            .expect("test-original.avif should exist"),
        &vec![1u8, 2, 3]
    );
    assert_ne!(
        objects.get("test.json").expect("test.json should exist"),
        &vec![4u8, 5, 6]
    );
    drop(objects);
}

#[tokio::test]
async fn test_same_image_same_hash() {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let img_path = dir.path().join("test.png");
    create_test_image(&img_path);

    let client = MockBucketClient::new("test-bucket");
    let payload1 = upload_image_variants(
        &img_path,
        &client,
        &[("medium", 80)],
        Some(OverridePolicy::Existing),
    )
    .await
    .expect("upload should succeed");

    let payload2 = upload_image_variants(
        &img_path,
        &client,
        &[("medium", 80)],
        Some(OverridePolicy::Existing),
    )
    .await
    .expect("upload should succeed");

    assert_eq!(payload1.original_hash, payload2.original_hash);
}

#[tokio::test]
async fn test_get_object_returns_none_for_missing() {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let img_path = dir.path().join("test.png");
    create_test_image(&img_path);

    let empty_client = MockBucketClient::new("test-bucket");
    let result = empty_client
        .get_object("nonexistent")
        .await
        .expect("get_object should succeed");
    assert!(result.is_none());

    let client = MockBucketClient::new("test-bucket");
    upload_image_variants(&img_path, &client, &[("medium", 80)], None)
        .await
        .expect("upload should succeed");

    let exists = client
        .get_object("test-original.avif")
        .await
        .expect("get_object should succeed");
    assert!(exists.is_some());

    let missing = client
        .get_object("nope.avif")
        .await
        .expect("get_object should succeed");
    assert!(missing.is_none());
}

#[tokio::test]
async fn test_override_existing_removes_orphaned_variants() {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let img_path = dir.path().join("photo.png");
    create_test_image(&img_path);

    let client = MockBucketClient::new("test-bucket");

    // First upload with a "medium" (80px) variant
    upload_image_variants(
        &img_path,
        &client,
        &[("medium", 80)],
        Some(OverridePolicy::Existing),
    )
    .await
    .expect("first upload should succeed");

    {
        let objects = client.objects.lock().expect("mock object lock poisoned");
        assert!(objects.contains_key("photo-medium.avif"));
        assert!(objects.contains_key("photo-medium.webp"));
    }

    // Re-upload without the "medium" size — old medium variants must be deleted
    upload_image_variants(&img_path, &client, &[], Some(OverridePolicy::Existing))
        .await
        .expect("second upload should succeed");

    let objects = client.objects.lock().expect("mock object lock poisoned");
    assert!(objects.contains_key("photo-original.avif"));
    assert!(objects.contains_key("photo-original.webp"));
    assert!(!objects.contains_key("photo-medium.avif"));
    assert!(!objects.contains_key("photo-medium.webp"));
}

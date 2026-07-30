use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use image_uploader::{upload_image_variants, BucketClient, OverridePolicy};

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
        self.objects.lock().unwrap().insert(key.to_string(), data);
        Ok(())
    }

    async fn object_exists(&self, key: &str) -> image_uploader::Result<bool> {
        Ok(self.objects.lock().unwrap().contains_key(key))
    }

    async fn get_object(&self, key: &str) -> image_uploader::Result<Option<Vec<u8>>> {
        Ok(self.objects.lock().unwrap().get(key).cloned())
    }

    async fn delete_object(&self, key: &str) -> image_uploader::Result<()> {
        self.objects.lock().unwrap().remove(key);
        Ok(())
    }

    async fn list_objects(&self, prefix: &str) -> image_uploader::Result<Vec<String>> {
        let objects = self.objects.lock().unwrap();
        let mut keys: Vec<String> = objects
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
        *pixel = image::Rgb([x as u8, y as u8, 128]);
    }
    img.save(path).unwrap();
}

#[tokio::test]
async fn test_basic_upload() {
    let dir = tempfile::tempdir().unwrap();
    let img_path = dir.path().join("test.png");
    create_test_image(&img_path);

    let client = MockBucketClient::new("test-bucket");
    let payload = upload_image_variants(&img_path, &client, &[("medium", 80)], None)
        .await
        .unwrap();

    assert_eq!(payload.original_hash.len(), 10);
    assert_eq!(payload.images.len(), 4);

    let objects = client.objects.lock().unwrap();

    assert!(objects.contains_key("test-original.avif"));
    assert!(objects.contains_key("test-original.webp"));
    assert!(objects.contains_key("test-medium.avif"));
    assert!(objects.contains_key("test-medium.webp"));

    assert!(objects.contains_key("test.json"));
    assert!(objects.contains_key("picture.yml"));

    let yaml_content = String::from_utf8_lossy(objects.get("picture.yml").unwrap());
    assert!(yaml_content.contains("test"));
    assert!(yaml_content.contains(&payload.original_hash));
}

#[tokio::test]
async fn test_skips_larger_sizes() {
    let dir = tempfile::tempdir().unwrap();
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
    .unwrap();

    assert_eq!(payload.images.len(), 4);

    let objects = client.objects.lock().unwrap();
    assert!(objects.contains_key("test-original.avif"));
    assert!(objects.contains_key("test-medium.avif"));
    assert!(!objects.contains_key("test-large.avif"));
    assert!(!objects.contains_key("test-huge.avif"));
}

#[tokio::test]
async fn test_override_none_errors_on_existing() {
    let dir = tempfile::tempdir().unwrap();
    let img_path = dir.path().join("test.png");
    create_test_image(&img_path);

    let client = MockBucketClient::new("test-bucket");
    client
        .objects
        .lock()
        .unwrap()
        .insert("test.json".to_string(), vec![]);

    let result =
        upload_image_variants(&img_path, &client, &[("medium", 80)], Some(OverridePolicy::None))
            .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn test_override_existing_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let img_path = dir.path().join("test.png");
    create_test_image(&img_path);

    let client = MockBucketClient::new("test-bucket");

    client
        .objects
        .lock()
        .unwrap()
        .insert("test-original.avif".to_string(), vec![1, 2, 3]);
    client
        .objects
        .lock()
        .unwrap()
        .insert("test.json".to_string(), vec![4, 5, 6]);

    upload_image_variants(
        &img_path,
        &client,
        &[("medium", 80)],
        Some(OverridePolicy::Existing),
    )
    .await
    .unwrap();

    let objects = client.objects.lock().unwrap();
    assert_ne!(
        objects.get("test-original.avif").unwrap(),
        &vec![1u8, 2, 3]
    );
    assert_ne!(objects.get("test.json").unwrap(), &vec![4u8, 5, 6]);
}

#[tokio::test]
async fn test_same_image_same_hash() {
    let dir = tempfile::tempdir().unwrap();
    let img_path = dir.path().join("test.png");
    create_test_image(&img_path);

    let client = MockBucketClient::new("test-bucket");
    let payload1 =
        upload_image_variants(&img_path, &client, &[("medium", 80)], Some(OverridePolicy::Existing))
            .await
            .unwrap();

    let payload2 =
        upload_image_variants(&img_path, &client, &[("medium", 80)], Some(OverridePolicy::Existing))
            .await
            .unwrap();

    assert_eq!(payload1.original_hash, payload2.original_hash);
}

#[tokio::test]
async fn test_get_object_returns_none_for_missing() {
    let dir = tempfile::tempdir().unwrap();
    let img_path = dir.path().join("test.png");
    create_test_image(&img_path);

    let empty_client = MockBucketClient::new("test-bucket");
    let result = empty_client.get_object("nonexistent").await.unwrap();
    assert!(result.is_none());

    let client = MockBucketClient::new("test-bucket");
    upload_image_variants(&img_path, &client, &[("medium", 80)], None)
        .await
        .unwrap();

    let exists = client.get_object("test-original.avif").await.unwrap();
    assert!(exists.is_some());

    let missing = client.get_object("nope.avif").await.unwrap();
    assert!(missing.is_none());
}

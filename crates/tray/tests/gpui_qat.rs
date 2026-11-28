use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AppContext, TestAppContext};
use image::{Rgb, RgbImage};
use image_bucket_core::UploadPayload;
use image_bucket_tray::backend::InMemoryBucketBackend;
use image_bucket_tray::model::{BucketProfile, JobStatus, TestOutcome};
use image_bucket_tray::state::{AppState, GlobalAppState, MainTab, Screen};
use image_bucket_tray::views::TrayAppView;
use image_bucket_uploader::PictureRecord;

fn test_profile() -> BucketProfile {
    BucketProfile {
        id: 1,
        name: "QAT Bucket".into(),
        bucket_name: "qat-bucket".into(),
        prefix: Some("uploads".into()),
        region: "us-east-1".into(),
        endpoint: None,
        access_key_id: "QAT_KEY".into(),
        secret_key: "QAT_SECRET".into(),
        secret_masked: "••••••••••••••••".into(),
        session_token: None,
        is_default: true,
        last_test: None,
    }
}

fn write_test_png(path: &PathBuf, width: u32, height: u32) {
    let mut img = RgbImage::new(width, height);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        *pixel = Rgb([(x % 256) as u8, (y % 256) as u8, 128]);
    }
    img.save(path).expect("failed to write test png");
}

fn write_test_svg(path: &PathBuf, fill: &str) {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><rect width="20" height="20" x="2" y="2" fill="{fill}"/></svg>"#
    );
    std::fs::write(path, svg).expect("failed to write test svg");
}

#[gpui::test]
async fn qat_mixed_batch_upload_end_to_end(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let pdf_path = tmp.path().join("report.pdf");
    let png_path = tmp.path().join("hero.png");
    let svg1_path = tmp.path().join("icon-search.svg");
    let svg2_path = tmp.path().join("icon-upload.svg");

    std::fs::write(&pdf_path, b"%PDF-1.4 dummy pdf content").unwrap();
    write_test_png(&png_path, 1000, 600);
    write_test_svg(&svg1_path, "#3b82f6");
    write_test_svg(&svg2_path, "#22c55e");

    let backend = InMemoryBucketBackend::new();
    let app_state =
        cx.new(|_| AppState::with_backend(Arc::new(backend.clone()), vec![test_profile()]));
    cx.update(|cx| {
        cx.set_global(GlobalAppState(app_state.clone()));
    });

    // Mount the real GPUI TrayAppView in a test window
    let _window = cx.add_window(|window, cx| TrayAppView::new(window, cx));

    app_state.update(cx, |s, cx| {
        s.enqueue_drop(vec![pdf_path, png_path, svg1_path, svg2_path], cx);
    });

    cx.run_until_parked();

    app_state.read_with(cx, |s, _| {
        assert_eq!(s.queue_summary(), (4, 4, 0));
        assert_eq!(s.sprites.len(), 1);
        assert_eq!(s.sprites[0].status, JobStatus::Done);
    });

    // Verify all originals were uploaded
    assert!(
        backend
            .get_stored_object("qat-bucket", "uploads/originals/report.pdf")
            .is_some()
    );
    assert!(
        backend
            .get_stored_object("qat-bucket", "uploads/originals/hero.png")
            .is_some()
    );
    assert!(
        backend
            .get_stored_object("qat-bucket", "uploads/originals/icon-search.svg")
            .is_some()
    );
    assert!(
        backend
            .get_stored_object("qat-bucket", "uploads/originals/icon-upload.svg")
            .is_some()
    );

    // Verify responsive AVIF/WebP derivatives (480w and 960w exist; 1440w skipped for 1000px image)
    for key in [
        "uploads/derivatives/hero/hero-480w.avif",
        "uploads/derivatives/hero/hero-480w.webp",
        "uploads/derivatives/hero/hero-960w.avif",
        "uploads/derivatives/hero/hero-960w.webp",
    ] {
        let bytes = backend
            .get_stored_object("qat-bucket", key)
            .unwrap_or_else(|| panic!("missing derivative {key}"));
        assert!(!bytes.is_empty(), "empty derivative {key}");
    }
    assert!(
        backend
            .get_stored_object("qat-bucket", "uploads/derivatives/hero/hero-1440w.avif")
            .is_none(),
        "1440w should be skipped for 1000px source"
    );

    // Verify JSON metadata and picture.yml catalog
    let json_bytes = backend
        .get_stored_object("qat-bucket", "uploads/hero.json")
        .expect("missing hero.json");
    let payload: UploadPayload = serde_json::from_slice(&json_bytes).expect("valid UploadPayload");
    assert_eq!(payload.original_hash.len(), 10);
    assert_eq!(payload.images.len(), 5); // original + 4 derivatives

    let yaml_bytes = backend
        .get_stored_object("qat-bucket", "uploads/picture.yml")
        .expect("missing picture.yml");
    let records: Vec<PictureRecord> =
        serde_yaml::from_slice(&yaml_bytes).expect("valid picture.yml");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].base_name, "hero");

    // Verify SVG sprite sheet was built and uploaded
    let sprite_bytes = backend
        .get_stored_object("qat-bucket", "uploads/sprites/sprite-batch-1.svg")
        .expect("missing sprite-batch-1.svg");
    let sprite_str = String::from_utf8(sprite_bytes).expect("utf8 sprite");
    assert!(sprite_str.contains("<svg"));
    assert!(sprite_str.contains("<pattern"));
}

#[gpui::test]
async fn qat_partial_derivative_failure_and_targeted_retry(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let png_path = tmp.path().join("banner.png");
    write_test_png(&png_path, 1000, 500);

    let backend = InMemoryBucketBackend::new();
    backend.fail_upload_once("uploads/derivatives/banner/banner-960w.webp");

    let app_state =
        cx.new(|_| AppState::with_backend(Arc::new(backend.clone()), vec![test_profile()]));
    cx.update(|cx| {
        cx.set_global(GlobalAppState(app_state.clone()));
    });
    let _window = cx.add_window(|window, cx| TrayAppView::new(window, cx));

    app_state.update(cx, |s, cx| {
        s.enqueue_drop(vec![png_path], cx);
    });
    cx.run_until_parked();

    let (job_id, failed_output_id) = app_state.read_with(cx, |s, _| {
        let job = &s.jobs[0];
        assert_eq!(job.original_status, JobStatus::Done);
        assert_eq!(job.overall_status(), JobStatus::Failed);
        assert!(job.original_succeeded_but_derivative_failed());
        let failed = job
            .derivatives
            .iter()
            .find(|d| d.status == JobStatus::Failed)
            .expect("expected failed derivative");
        assert_eq!(failed.label, "960w.webp");
        (job.id, failed.id)
    });

    // Retry only the failed derivative
    app_state.update(cx, |s, cx| {
        s.retry_output(job_id, failed_output_id, cx);
    });
    cx.run_until_parked();

    app_state.read_with(cx, |s, _| {
        assert_eq!(s.queue_summary(), (1, 1, 0));
        assert_eq!(s.jobs[0].overall_status(), JobStatus::Done);
    });
    assert!(
        backend
            .get_stored_object("qat-bucket", "uploads/derivatives/banner/banner-960w.webp")
            .is_some()
    );
}

#[gpui::test]
async fn qat_assets_tab_refresh_and_error_handling(cx: &mut TestAppContext) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let png_path = tmp.path().join("photo.png");
    let svg_path = tmp.path().join("logo.svg");
    write_test_png(&png_path, 600, 400);
    write_test_svg(&svg_path, "#f59e0b");

    let backend = InMemoryBucketBackend::new();
    let app_state =
        cx.new(|_| AppState::with_backend(Arc::new(backend.clone()), vec![test_profile()]));
    cx.update(|cx| {
        cx.set_global(GlobalAppState(app_state.clone()));
    });
    let _window = cx.add_window(|window, cx| TrayAppView::new(window, cx));

    app_state.update(cx, |s, cx| {
        s.enqueue_drop(vec![png_path, svg_path], cx);
    });
    cx.run_until_parked();

    // Switch to Assets tab, clear local cache, and refresh from backend
    app_state.update(cx, |s, cx| {
        s.active_tab = MainTab::Assets;
        s.assets_by_bucket.clear();
        s.refresh_assets(cx);
    });
    cx.run_until_parked();

    app_state.read_with(cx, |s, _| {
        let assets = s.assets_by_bucket.get(&1).expect("bucket 1 assets");
        assert!(assets.load_error.is_none());
        assert_eq!(assets.originals.len(), 2);
        let photo = assets
            .originals
            .iter()
            .find(|o| o.name == "photo.png")
            .expect("photo.png in assets");
        assert_eq!(photo.variants.len(), 2); // 480w.avif + 480w.webp
        assert_eq!(assets.sprites.len(), 1);
    });

    // Inject list failure and verify error state
    backend.set_list_failure("qat-bucket", true);
    app_state.update(cx, |s, cx| {
        s.refresh_assets(cx);
    });
    cx.run_until_parked();

    app_state.read_with(cx, |s, _| {
        let assets = s.assets_by_bucket.get(&1).expect("bucket 1 assets");
        assert!(assets.load_error.is_some());
    });
}

#[gpui::test]
async fn qat_settings_connection_test_ok_and_failed(cx: &mut TestAppContext) {
    let backend = InMemoryBucketBackend::new();
    let app_state =
        cx.new(|_| AppState::with_backend(Arc::new(backend.clone()), vec![test_profile()]));
    cx.update(|cx| {
        cx.set_global(GlobalAppState(app_state.clone()));
    });
    let _window = cx.add_window(|window, cx| TrayAppView::new(window, cx));

    app_state.update(cx, |s, cx| {
        s.screen = Screen::Settings;
        s.test_bucket_connection(1, cx);
    });
    cx.run_until_parked();

    app_state.read_with(cx, |s, _| {
        assert!(matches!(s.buckets[0].last_test, Some(TestOutcome::Ok(_))));
    });

    backend.set_list_failure("qat-bucket", true);
    app_state.update(cx, |s, cx| {
        s.test_bucket_connection(1, cx);
    });
    cx.run_until_parked();

    app_state.read_with(cx, |s, _| {
        assert!(matches!(
            s.buckets[0].last_test,
            Some(TestOutcome::Failed(_))
        ));
    });
}

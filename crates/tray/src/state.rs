use std::collections::HashMap;
use std::path::PathBuf;

use gpui::{Entity, Global};

use crate::model::{
    AssetOriginal, AssetSprite, AssetVariant, BatchSpriteJob, BucketAssets, BucketProfile,
    FileJob, FileKind, JobStatus, TestOutcome, build_raster_derivatives,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainTab {
    Upload,
    Assets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Main,
    Settings,
}

pub struct GlobalAppState(pub Entity<AppState>);

impl Global for GlobalAppState {}

pub struct AppState {
    pub screen: Screen,
    pub active_tab: MainTab,
    pub pinned: bool,
    pub is_dragging_over: bool,
    pub dropdown_open: bool,

    pub buckets: Vec<BucketProfile>,
    pub selected_bucket_id: u64,

    pub jobs: Vec<FileJob>,
    pub sprites: Vec<BatchSpriteJob>,
    pub assets_by_bucket: HashMap<u64, BucketAssets>,

    pub simulate_derivative_failure: bool,
    pub editing_bucket_id: Option<u64>,

    next_id: u64,
    next_batch_id: u64,
}

impl AppState {
    pub fn new() -> Self {
        let buckets = vec![
            BucketProfile {
                id: 1,
                name: "Blog Media (R2)".into(),
                bucket_name: "blog-media-prod".into(),
                prefix: Some("uploads".into()),
                region: "auto".into(),
                endpoint: Some("https://demo-account.r2.cloudflarestorage.com".into()),
                access_key_id: "R2_DUMMY_KEY_01".into(),
                secret_masked: "•••••••••••••••• (dummy)".into(),
                session_token: None,
                is_default: true,
                last_test: Some(TestOutcome::Ok("Connected (42 ms · simulated)".into())),
            },
            BucketProfile {
                id: 2,
                name: "Docs Assets (S3)".into(),
                bucket_name: "acme-docs-assets".into(),
                prefix: Some("site-media".into()),
                region: "us-east-1".into(),
                endpoint: None,
                access_key_id: "AKIA_DUMMY_DOCS_02".into(),
                secret_masked: "•••••••••••••••• (dummy)".into(),
                session_token: Some("STS_DUMMY_TOKEN".into()),
                is_default: false,
                last_test: None,
            },
            BucketProfile {
                id: 3,
                name: "Staging Bucket (R2)".into(),
                bucket_name: "staging-drop-bucket".into(),
                prefix: None,
                region: "auto".into(),
                endpoint: Some("https://staging.r2.cloudflarestorage.com".into()),
                access_key_id: "R2_DUMMY_STAGE_03".into(),
                secret_masked: "•••••••••••••••• (dummy)".into(),
                session_token: None,
                is_default: false,
                last_test: None,
            },
        ];

        let mut assets_by_bucket = HashMap::new();
        assets_by_bucket.insert(
            1,
            BucketAssets {
                originals: vec![
                    AssetOriginal {
                        name: "hero-banner.png".into(),
                        kind: FileKind::Raster,
                        key: "uploads/originals/hero-banner.png".into(),
                        size_label: "2.4 MB · 2400×1350".into(),
                        variants: vec![
                            AssetVariant {
                                label: "480w.avif".into(),
                                key: "uploads/derivatives/hero-banner/hero-banner-480w.avif".into(),
                                size_label: "18 KB".into(),
                            },
                            AssetVariant {
                                label: "480w.webp".into(),
                                key: "uploads/derivatives/hero-banner/hero-banner-480w.webp".into(),
                                size_label: "24 KB".into(),
                            },
                            AssetVariant {
                                label: "960w.avif".into(),
                                key: "uploads/derivatives/hero-banner/hero-banner-960w.avif".into(),
                                size_label: "54 KB".into(),
                            },
                            AssetVariant {
                                label: "960w.webp".into(),
                                key: "uploads/derivatives/hero-banner/hero-banner-960w.webp".into(),
                                size_label: "72 KB".into(),
                            },
                            AssetVariant {
                                label: "1440w.avif".into(),
                                key: "uploads/derivatives/hero-banner/hero-banner-1440w.avif".into(),
                                size_label: "112 KB".into(),
                            },
                            AssetVariant {
                                label: "1440w.webp".into(),
                                key: "uploads/derivatives/hero-banner/hero-banner-1440w.webp".into(),
                                size_label: "148 KB".into(),
                            },
                        ],
                    },
                    AssetOriginal {
                        name: "release-notes.pdf".into(),
                        kind: FileKind::Ordinary,
                        key: "uploads/originals/release-notes.pdf".into(),
                        size_label: "412 KB".into(),
                        variants: vec![],
                    },
                ],
                sprites: vec![AssetSprite {
                    name: "sprite-batch-0.svg".into(),
                    key: "uploads/sprites/sprite-batch-0.svg".into(),
                    symbol_count: 4,
                    batch_label: "Batch #0 (nav-icons)".into(),
                }],
                load_error: None,
            },
        );
        assets_by_bucket.insert(
            2,
            BucketAssets {
                originals: vec![AssetOriginal {
                    name: "architecture-diagram.svg".into(),
                    kind: FileKind::Svg,
                    key: "site-media/originals/architecture-diagram.svg".into(),
                    size_label: "34 KB".into(),
                    variants: vec![],
                }],
                sprites: vec![AssetSprite {
                    name: "sprite-batch-docs.svg".into(),
                    key: "site-media/sprites/sprite-batch-docs.svg".into(),
                    symbol_count: 2,
                    batch_label: "Docs icons batch".into(),
                }],
                load_error: None,
            },
        );
        assets_by_bucket.insert(3, BucketAssets::default());

        Self {
            screen: Screen::Main,
            active_tab: MainTab::Upload,
            pinned: false,
            is_dragging_over: false,
            dropdown_open: false,
            buckets,
            selected_bucket_id: 1,
            jobs: Vec::new(),
            sprites: Vec::new(),
            assets_by_bucket,
            simulate_derivative_failure: true,
            editing_bucket_id: None,
            next_id: 100,
            next_batch_id: 1,
        }
    }

    pub fn selected_bucket(&self) -> &BucketProfile {
        self.buckets
            .iter()
            .find(|b| b.id == self.selected_bucket_id)
            .or_else(|| self.buckets.first())
            .expect("at least one bucket profile")
    }

    pub fn enqueue_drop(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let bucket = self.selected_bucket().clone();
        let batch_id = self.next_batch_id;
        self.next_batch_id += 1;

        let mut svg_names = Vec::new();

        for path in paths {
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unnamed")
                .to_string();
            let stem = path
                .file_stem()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            let kind = FileKind::from_path(&path);

            self.next_id += 1;
            let job_id = self.next_id;

            let derivatives = if kind == FileKind::Raster {
                build_raster_derivatives(
                    &stem,
                    &bucket,
                    2400,
                    &mut self.next_id,
                    self.simulate_derivative_failure,
                )
            } else {
                Vec::new()
            };

            if kind == FileKind::Svg {
                svg_names.push(file_name.clone());
            }

            let original_key = bucket.key_for(&format!("originals/{file_name}"));

            self.jobs.insert(
                0,
                FileJob {
                    id: job_id,
                    batch_id,
                    file_name,
                    file_path: path,
                    kind,
                    destination_id: bucket.id,
                    destination_name: bucket.name.clone(),
                    destination_bucket: bucket.bucket_name.clone(),
                    destination_prefix: bucket.prefix.clone(),
                    original_key,
                    original_status: JobStatus::Queued,
                    original_progress: Some(0.0),
                    original_error: None,
                    derivatives,
                    expanded: true,
                },
            );
        }

        if !svg_names.is_empty() {
            self.next_id += 1;
            let sprite_id = self.next_id;
            let key = bucket.key_for(&format!("sprites/sprite-batch-{batch_id}.svg"));
            self.sprites.insert(
                0,
                BatchSpriteJob {
                    id: sprite_id,
                    batch_id,
                    source_svgs: svg_names,
                    destination_id: bucket.id,
                    destination_name: bucket.name.clone(),
                    destination_bucket: bucket.bucket_name.clone(),
                    destination_prefix: bucket.prefix.clone(),
                    key,
                    status: JobStatus::Queued,
                    progress: None, // indeterminate during SVG sprite assembly
                    error: None,
                },
            );
        }
    }

    pub fn enqueue_demo_mixed_batch(&mut self) {
        self.enqueue_drop(vec![
            PathBuf::from("/Users/demo/Desktop/quarterly-report.pdf"),
            PathBuf::from("/Users/demo/Desktop/product-hero.png"),
            PathBuf::from("/Users/demo/Desktop/icon-search.svg"),
            PathBuf::from("/Users/demo/Desktop/icon-upload.svg"),
        ]);
    }

    pub fn toggle_expand(&mut self, job_id: u64) {
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == job_id) {
            job.expanded = !job.expanded;
        }
    }

    pub fn retry_job(&mut self, job_id: u64) {
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == job_id) {
            // Only retry unfinished work — never re-upload Done items
            if job.original_status == JobStatus::Failed || job.original_status == JobStatus::Cancelled {
                job.original_status = JobStatus::Queued;
                job.original_progress = Some(0.0);
                job.original_error = None;
            }
            for d in &mut job.derivatives {
                if d.status == JobStatus::Failed || d.status == JobStatus::Cancelled {
                    d.status = JobStatus::Queued;
                    d.progress = Some(0.0);
                    d.error = None;
                    d.fail_once = false;
                }
            }
        }
    }

    pub fn retry_output(&mut self, job_id: u64, output_id: u64) {
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == job_id) {
            if let Some(d) = job.derivatives.iter_mut().find(|d| d.id == output_id) {
                if d.status == JobStatus::Failed || d.status == JobStatus::Cancelled {
                    d.status = JobStatus::Queued;
                    d.progress = Some(0.0);
                    d.error = None;
                    d.fail_once = false;
                }
            }
        }
    }

    pub fn cancel_job(&mut self, job_id: u64) {
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == job_id) {
            if job.original_status.is_active() {
                job.original_status = JobStatus::Cancelled;
            }
            for d in &mut job.derivatives {
                if d.status.is_active() {
                    d.status = JobStatus::Cancelled;
                }
            }
        }
    }

    pub fn retry_sprite(&mut self, sprite_id: u64) {
        if let Some(sprite) = self.sprites.iter_mut().find(|s| s.id == sprite_id) {
            if sprite.status == JobStatus::Failed || sprite.status == JobStatus::Cancelled {
                sprite.status = JobStatus::Queued;
                sprite.progress = None;
                sprite.error = None;
            }
        }
    }

    pub fn cancel_sprite(&mut self, sprite_id: u64) {
        if let Some(sprite) = self.sprites.iter_mut().find(|s| s.id == sprite_id) {
            if sprite.status.is_active() {
                sprite.status = JobStatus::Cancelled;
            }
        }
    }

    pub fn set_default_bucket(&mut self, bucket_id: u64) {
        for b in &mut self.buckets {
            b.is_default = b.id == bucket_id;
        }
    }

    pub fn add_dummy_bucket(&mut self) {
        self.next_id += 1;
        let id = self.next_id;
        let num = self.buckets.len() + 1;
        self.buckets.push(BucketProfile {
            id,
            name: format!("Custom Bucket #{num}"),
            bucket_name: format!("my-bucket-{num}"),
            prefix: Some("drops".into()),
            region: "us-west-2".into(),
            endpoint: None,
            access_key_id: format!("AKIA_DUMMY_{num:02}"),
            secret_masked: "•••••••••••••••• (dummy)".into(),
            session_token: None,
            is_default: false,
            last_test: None,
        });
        self.assets_by_bucket.insert(id, BucketAssets::default());
        self.editing_bucket_id = Some(id);
    }

    pub fn test_bucket_connection(&mut self, bucket_id: u64) {
        if let Some(b) = self.buckets.iter_mut().find(|b| b.id == bucket_id) {
            if b.bucket_name.contains("staging") {
                b.last_test = Some(TestOutcome::Failed(
                    "403 AccessDenied (simulated)".into(),
                ));
            } else {
                b.last_test = Some(TestOutcome::Ok(
                    "Connected · ListBucket OK (simulated)".into(),
                ));
            }
        }
    }

    pub fn cycle_bucket_prefix(&mut self, bucket_id: u64) {
        if let Some(b) = self.buckets.iter_mut().find(|b| b.id == bucket_id) {
            b.prefix = match b.prefix.as_deref() {
                None => Some("uploads".into()),
                Some("uploads") => Some("media/2026".into()),
                Some("media/2026") => Some("drops".into()),
                _ => None,
            };
        }
    }

    pub fn toggle_bucket_session_token(&mut self, bucket_id: u64) {
        if let Some(b) = self.buckets.iter_mut().find(|b| b.id == bucket_id) {
            if b.session_token.is_some() {
                b.session_token = None;
            } else {
                b.session_token = Some("STS_DUMMY_SESSION_TOKEN".into());
            }
        }
    }

    pub fn toggle_assets_load_error(&mut self) {
        let entry = self
            .assets_by_bucket
            .entry(self.selected_bucket_id)
            .or_default();
        if entry.load_error.is_some() {
            entry.load_error = None;
        } else {
            entry.load_error = Some("Simulated network timeout while listing bucket prefix.".into());
        }
    }

    pub fn refresh_assets(&mut self) {
        let entry = self
            .assets_by_bucket
            .entry(self.selected_bucket_id)
            .or_default();
        entry.load_error = None;
    }

    /// Header summary counts: `(completed_files, total_files, failed_count)`.
    pub fn queue_summary(&self) -> (usize, usize, usize) {
        let total = self.jobs.len();
        let completed = self
            .jobs
            .iter()
            .filter(|j| j.overall_status() == JobStatus::Done)
            .count();
        let failed = self.jobs.iter().filter(|j| j.has_failure()).count()
            + self
                .sprites
                .iter()
                .filter(|s| s.status == JobStatus::Failed)
                .count();
        (completed, total, failed)
    }

    /// Advance simulated jobs by one tick (~150ms). Returns `true` if any state changed.
    pub fn tick_simulation(&mut self) -> bool {
        let mut changed = false;
        let mut newly_completed_jobs: Vec<(u64, AssetOriginal)> = Vec::new();
        let mut newly_completed_sprites: Vec<(u64, AssetSprite)> = Vec::new();

        for job in &mut self.jobs {
            let was_done = job.overall_status() == JobStatus::Done;

            // Advance original
            match job.original_status {
                JobStatus::Queued => {
                    job.original_status = JobStatus::Preparing;
                    job.original_progress = Some(0.1);
                    changed = true;
                }
                JobStatus::Preparing => {
                    job.original_status = JobStatus::Uploading;
                    job.original_progress = Some(0.25);
                    changed = true;
                }
                JobStatus::Uploading => {
                    let next = (job.original_progress.unwrap_or(0.25) + 0.25).min(1.0);
                    job.original_progress = Some(next);
                    if next >= 1.0 {
                        job.original_status = JobStatus::Done;
                    }
                    changed = true;
                }
                _ => {}
            }

            // Advance derivatives independently (conversion failure never blocks original)
            for d in &mut job.derivatives {
                match d.status {
                    JobStatus::Queued => {
                        d.status = JobStatus::Preparing;
                        d.progress = None; // indeterminate while encoding
                        changed = true;
                    }
                    JobStatus::Preparing => {
                        d.status = JobStatus::Uploading;
                        d.progress = Some(0.2);
                        changed = true;
                    }
                    JobStatus::Uploading => {
                        let next = (d.progress.unwrap_or(0.2) + 0.2).min(1.0);
                        if d.fail_once && next >= 0.6 {
                            d.fail_once = false;
                            d.status = JobStatus::Failed;
                            d.progress = Some(0.6);
                            d.error = Some("Simulated WebP upload error (retryable)".into());
                        } else {
                            d.progress = Some(next);
                            if next >= 1.0 {
                                d.status = JobStatus::Done;
                            }
                        }
                        changed = true;
                    }
                    _ => {}
                }
            }

            if !was_done && job.overall_status() == JobStatus::Done {
                newly_completed_jobs.push((
                    job.destination_id,
                    AssetOriginal {
                        name: job.file_name.clone(),
                        kind: job.kind.clone(),
                        key: job.original_key.clone(),
                        size_label: "Uploaded just now".into(),
                        variants: job
                            .derivatives
                            .iter()
                            .map(|d| AssetVariant {
                                label: d.label.clone(),
                                key: d.key.clone(),
                                size_label: "Generated".into(),
                            })
                            .collect(),
                    },
                ));
            }
        }

        for sprite in &mut self.sprites {
            let was_done = sprite.status == JobStatus::Done;
            match sprite.status {
                JobStatus::Queued => {
                    sprite.status = JobStatus::Preparing;
                    sprite.progress = None;
                    changed = true;
                }
                JobStatus::Preparing => {
                    sprite.status = JobStatus::Uploading;
                    sprite.progress = Some(0.35);
                    changed = true;
                }
                JobStatus::Uploading => {
                    let next = (sprite.progress.unwrap_or(0.35) + 0.35).min(1.0);
                    sprite.progress = Some(next);
                    if next >= 1.0 {
                        sprite.status = JobStatus::Done;
                    }
                    changed = true;
                }
                _ => {}
            }

            if !was_done && sprite.status == JobStatus::Done {
                newly_completed_sprites.push((
                    sprite.destination_id,
                    AssetSprite {
                        name: format!("sprite-batch-{}.svg", sprite.batch_id),
                        key: sprite.key.clone(),
                        symbol_count: sprite.source_svgs.len(),
                        batch_label: format!("Batch #{}", sprite.batch_id),
                    },
                ));
            }
        }

        for (bucket_id, asset) in newly_completed_jobs {
            self.assets_by_bucket
                .entry(bucket_id)
                .or_default()
                .originals
                .insert(0, asset);
        }
        for (bucket_id, sprite) in newly_completed_sprites {
            self.assets_by_bucket
                .entry(bucket_id)
                .or_default()
                .sprites
                .insert(0, sprite);
        }

        changed
    }
}

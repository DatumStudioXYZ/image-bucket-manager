use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use gpui::{Context, Entity, Global};
use image_bucket_core::ImageDetail;
use image_bucket_transcoder::{compute_hash, decode_image, image_dimensions};

use crate::backend::{
    AwsBucketBackend, BucketBackend, build_svg_sprite, encode_derivative, load_initial_buckets,
    parse_bucket_assets, update_catalog_and_metadata,
};
use crate::model::{
    AssetOriginal, AssetSprite, AssetVariant, BatchSpriteJob, BucketAssets, BucketProfile, FileJob,
    FileKind, JobStatus, TestOutcome, build_raster_derivatives,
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

    pub editing_bucket_id: Option<u64>,

    backend: Arc<dyn BucketBackend>,
    runtime: Arc<tokio::runtime::Runtime>,
    job_cancels: HashMap<u64, Arc<AtomicBool>>,
    sprite_cancels: HashMap<u64, Arc<AtomicBool>>,

    next_id: u64,
    next_batch_id: u64,
}

impl AppState {
    pub fn new() -> Self {
        let buckets = load_initial_buckets();
        Self::with_backend(Arc::new(AwsBucketBackend), buckets)
    }

    pub fn with_backend(backend: Arc<dyn BucketBackend>, buckets: Vec<BucketProfile>) -> Self {
        let selected_bucket_id = buckets
            .iter()
            .find(|b| b.is_default)
            .or_else(|| buckets.first())
            .map(|b| b.id)
            .unwrap_or(1);

        let mut assets_by_bucket = HashMap::new();
        for b in &buckets {
            assets_by_bucket.insert(b.id, BucketAssets::default());
        }

        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("failed to build tokio runtime"),
        );

        Self {
            screen: Screen::Main,
            active_tab: MainTab::Upload,
            pinned: false,
            is_dragging_over: false,
            dropdown_open: false,
            buckets,
            selected_bucket_id,
            jobs: Vec::new(),
            sprites: Vec::new(),
            assets_by_bucket,
            editing_bucket_id: None,
            backend,
            runtime,
            job_cancels: HashMap::new(),
            sprite_cancels: HashMap::new(),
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

    pub fn bucket_by_id(&self, id: u64) -> Option<&BucketProfile> {
        self.buckets.iter().find(|b| b.id == id)
    }

    pub fn enqueue_drop(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let bucket = self.selected_bucket().clone();
        let batch_id = self.next_batch_id;
        self.next_batch_id += 1;

        let mut svg_names = Vec::new();
        let mut svg_paths = Vec::new();
        let mut spawned_job_ids = Vec::new();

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
                let source_width = image_dimensions(&path)
                    .ok()
                    .map(|(w, _)| w)
                    .unwrap_or(2400);
                build_raster_derivatives(&stem, &bucket, source_width, &mut self.next_id)
            } else {
                Vec::new()
            };

            if kind == FileKind::Svg {
                svg_names.push(file_name.clone());
                svg_paths.push(path.clone());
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
            spawned_job_ids.push(job_id);
        }

        let spawned_sprite_id = if !svg_names.is_empty() {
            self.next_id += 1;
            let sprite_id = self.next_id;
            let key = bucket.key_for(&format!("sprites/sprite-batch-{batch_id}.svg"));
            self.sprites.insert(
                0,
                BatchSpriteJob {
                    id: sprite_id,
                    batch_id,
                    source_svgs: svg_names,
                    source_svg_paths: svg_paths,
                    destination_id: bucket.id,
                    destination_name: bucket.name.clone(),
                    destination_bucket: bucket.bucket_name.clone(),
                    destination_prefix: bucket.prefix.clone(),
                    key,
                    status: JobStatus::Queued,
                    progress: None,
                    error: None,
                },
            );
            Some(sprite_id)
        } else {
            None
        };

        cx.notify();

        for job_id in spawned_job_ids {
            self.spawn_file_job(job_id, cx);
        }
        if let Some(sprite_id) = spawned_sprite_id {
            self.spawn_sprite_job(sprite_id, cx);
        }
    }

    fn spawn_file_job(&mut self, job_id: u64, cx: &mut Context<Self>) {
        let Some(job) = self.jobs.iter().find(|j| j.id == job_id).cloned() else {
            return;
        };
        let Some(profile) = self.bucket_by_id(job.destination_id).cloned() else {
            return;
        };

        let cancel = Arc::new(AtomicBool::new(false));
        self.job_cancels.insert(job_id, cancel.clone());

        let backend = self.backend.clone();
        let runtime = self.runtime.clone();

        cx.spawn(async move |this, cx| {
            // 1. Obtain storage client
            let client = match cx
                .background_executor()
                .spawn({
                    let backend = backend.clone();
                    let profile = profile.clone();
                    let runtime = runtime.clone();
                    async move { runtime.block_on(backend.client_for(&profile)) }
                })
                .await
            {
                Ok(c) => c,
                Err(err) => {
                    let _ = this.update(cx, |s, cx| {
                        if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job_id) {
                            if j.original_status.is_active() {
                                j.original_status = JobStatus::Failed;
                                j.original_error = Some(err.clone());
                            }
                            for d in &mut j.derivatives {
                                if d.status.is_active() {
                                    d.status = JobStatus::Failed;
                                    d.error = Some(err.clone());
                                }
                            }
                        }
                        cx.notify();
                    });
                    return;
                }
            };

            // 2. Read file bytes once
            let file_path = job.file_path.clone();
            let bytes = match cx
                .background_executor()
                .spawn(async move { std::fs::read(&file_path).map_err(|e| e.to_string()) })
                .await
            {
                Ok(b) => Arc::new(b),
                Err(err) => {
                    let _ = this.update(cx, |s, cx| {
                        if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job_id) {
                            if j.original_status.is_active() {
                                j.original_status = JobStatus::Failed;
                                j.original_error = Some(err.clone());
                            }
                            for d in &mut j.derivatives {
                                if d.status.is_active() {
                                    d.status = JobStatus::Failed;
                                    d.error = Some(err.clone());
                                }
                            }
                        }
                        cx.notify();
                    });
                    return;
                }
            };

            // 3. Upload original if not already Done
            if job.original_status != JobStatus::Done && !cancel.load(Ordering::Relaxed) {
                let _ = this.update(cx, |s, cx| {
                    if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job_id) {
                        j.original_status = JobStatus::Uploading;
                        j.original_progress = Some(0.5);
                        j.original_error = None;
                    }
                    cx.notify();
                });

                let orig_res = cx
                    .background_executor()
                    .spawn({
                        let client = client.clone();
                        let key = job.original_key.clone();
                        let data = (*bytes).clone();
                        let runtime = runtime.clone();
                        async move { runtime.block_on(client.upload(&key, data)) }
                    })
                    .await;

                if cancel.load(Ordering::Relaxed) {
                    return;
                }

                let _ = this.update(cx, |s, cx| {
                    if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job_id) {
                        match orig_res {
                            Ok(()) => {
                                j.original_status = JobStatus::Done;
                                j.original_progress = Some(1.0);
                                j.original_error = None;
                            }
                            Err(err) => {
                                j.original_status = JobStatus::Failed;
                                j.original_error = Some(err);
                            }
                        }
                    }
                    cx.notify();
                });
            }

            // 4. Process and upload raster derivatives independently
            if job.kind == FileKind::Raster && !job.derivatives.is_empty() {
                let decoded = match cx
                    .background_executor()
                    .spawn({
                        let bytes = bytes.clone();
                        async move { decode_image(&bytes).map_err(|e| e.to_string()) }
                    })
                    .await
                {
                    Ok(img) => Arc::new(img),
                    Err(err) => {
                        let _ = this.update(cx, |s, cx| {
                            if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job_id) {
                                for d in &mut j.derivatives {
                                    if d.status.is_active() {
                                        d.status = JobStatus::Failed;
                                        d.error = Some(err.clone());
                                    }
                                }
                            }
                            cx.notify();
                        });
                        return;
                    }
                };

                for deriv in &job.derivatives {
                    if deriv.status == JobStatus::Done || cancel.load(Ordering::Relaxed) {
                        continue;
                    }
                    let did = deriv.id;
                    let width = deriv.width;
                    let format = deriv.format.clone();
                    let key = deriv.key.clone();

                    let _ = this.update(cx, |s, cx| {
                        if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job_id) {
                            if let Some(d) = j.derivatives.iter_mut().find(|d| d.id == did) {
                                d.status = JobStatus::Preparing;
                                d.progress = None;
                                d.error = None;
                            }
                        }
                        cx.notify();
                    });

                    let encoded = cx
                        .background_executor()
                        .spawn({
                            let decoded = decoded.clone();
                            let format = format.clone();
                            async move { encode_derivative(&decoded, width, &format) }
                        })
                        .await;

                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }

                    let encoded_bytes = match encoded {
                        Ok(b) => b,
                        Err(err) => {
                            let _ = this.update(cx, |s, cx| {
                                if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job_id) {
                                    if let Some(d) = j.derivatives.iter_mut().find(|d| d.id == did)
                                    {
                                        d.status = JobStatus::Failed;
                                        d.error = Some(err);
                                    }
                                }
                                cx.notify();
                            });
                            continue;
                        }
                    };

                    let _ = this.update(cx, |s, cx| {
                        if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job_id) {
                            if let Some(d) = j.derivatives.iter_mut().find(|d| d.id == did) {
                                d.status = JobStatus::Uploading;
                                d.progress = Some(0.6);
                            }
                        }
                        cx.notify();
                    });

                    let up_res = cx
                        .background_executor()
                        .spawn({
                            let client = client.clone();
                            let key = key.clone();
                            let runtime = runtime.clone();
                            async move { runtime.block_on(client.upload(&key, encoded_bytes)) }
                        })
                        .await;

                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }

                    let _ = this.update(cx, |s, cx| {
                        if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job_id) {
                            if let Some(d) = j.derivatives.iter_mut().find(|d| d.id == did) {
                                match up_res {
                                    Ok(()) => {
                                        d.status = JobStatus::Done;
                                        d.progress = Some(1.0);
                                        d.error = None;
                                    }
                                    Err(err) => {
                                        d.status = JobStatus::Failed;
                                        d.error = Some(err);
                                    }
                                }
                            }
                        }
                        cx.notify();
                    });
                }

                // 5. Update JSON metadata + picture.yml catalog if all done
                let all_done = this
                    .read_with(cx, |s, _| {
                        s.jobs
                            .iter()
                            .find(|j| j.id == job_id)
                            .is_some_and(|j| j.overall_status() == JobStatus::Done)
                    })
                    .unwrap_or(false);

                if all_done {
                    let stem = job
                        .file_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("image")
                        .to_string();
                    let hash = compute_hash(bytes.as_slice());
                    let mut details = vec![ImageDetail {
                        key: job.original_key.clone(),
                        size: "original".into(),
                        format: job
                            .file_path
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("bin")
                            .to_ascii_lowercase(),
                    }];
                    for d in &job.derivatives {
                        details.push(ImageDetail {
                            key: d.key.clone(),
                            size: format!("{}w", d.width),
                            format: d.format.clone(),
                        });
                    }
                    let prefix = profile.prefix.clone();
                    let _ = cx
                        .background_executor()
                        .spawn({
                            let client = client.clone();
                            let runtime = runtime.clone();
                            async move {
                                runtime.block_on(update_catalog_and_metadata(
                                    client.as_ref(),
                                    prefix.as_deref(),
                                    &stem,
                                    &hash,
                                    details,
                                ))
                            }
                        })
                        .await;
                }
            }

            // 6. Record completed asset in local cache
            let _ = this.update(cx, |s, cx| {
                if let Some(j) = s.jobs.iter().find(|j| j.id == job_id).cloned() {
                    if j.overall_status() == JobStatus::Done {
                        s.record_completed_job(&j);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn spawn_single_derivative(&mut self, job_id: u64, output_id: u64, cx: &mut Context<Self>) {
        let Some(job) = self.jobs.iter().find(|j| j.id == job_id).cloned() else {
            return;
        };
        let Some(deriv) = job
            .derivatives
            .iter()
            .find(|d| d.id == output_id)
            .cloned()
        else {
            return;
        };
        let Some(profile) = self.bucket_by_id(job.destination_id).cloned() else {
            return;
        };

        let backend = self.backend.clone();
        let runtime = self.runtime.clone();

        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |s, cx| {
                if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job_id) {
                    if let Some(d) = j.derivatives.iter_mut().find(|d| d.id == output_id) {
                        d.status = JobStatus::Preparing;
                        d.progress = None;
                        d.error = None;
                    }
                }
                cx.notify();
            });

            let result = cx
                .background_executor()
                .spawn({
                    let backend = backend.clone();
                    let profile = profile.clone();
                    let runtime = runtime.clone();
                    let file_path = job.file_path.clone();
                    let width = deriv.width;
                    let format = deriv.format.clone();
                    let key = deriv.key.clone();
                    async move {
                        let bytes = std::fs::read(&file_path).map_err(|e| e.to_string())?;
                        let img = decode_image(&bytes).map_err(|e| e.to_string())?;
                        let encoded = encode_derivative(&img, width, &format)?;
                        let client = runtime.block_on(backend.client_for(&profile))?;
                        runtime.block_on(client.upload(&key, encoded))?;
                        Ok::<(), String>(())
                    }
                })
                .await;

            let _ = this.update(cx, |s, cx| {
                if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job_id) {
                    if let Some(d) = j.derivatives.iter_mut().find(|d| d.id == output_id) {
                        match result {
                            Ok(()) => {
                                d.status = JobStatus::Done;
                                d.progress = Some(1.0);
                                d.error = None;
                            }
                            Err(err) => {
                                d.status = JobStatus::Failed;
                                d.error = Some(err);
                            }
                        }
                    }
                }
                if let Some(j) = s.jobs.iter().find(|j| j.id == job_id).cloned() {
                    if j.overall_status() == JobStatus::Done {
                        s.record_completed_job(&j);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn spawn_sprite_job(&mut self, sprite_id: u64, cx: &mut Context<Self>) {
        let Some(sprite) = self.sprites.iter().find(|s| s.id == sprite_id).cloned() else {
            return;
        };
        let Some(profile) = self.bucket_by_id(sprite.destination_id).cloned() else {
            return;
        };

        let cancel = Arc::new(AtomicBool::new(false));
        self.sprite_cancels.insert(sprite_id, cancel.clone());

        let backend = self.backend.clone();
        let runtime = self.runtime.clone();

        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |s, cx| {
                if let Some(sp) = s.sprites.iter_mut().find(|sp| sp.id == sprite_id) {
                    sp.status = JobStatus::Preparing;
                    sp.progress = None;
                    sp.error = None;
                }
                cx.notify();
            });

            let sprite_bytes = match cx
                .background_executor()
                .spawn({
                    let paths = sprite.source_svg_paths.clone();
                    async move { build_svg_sprite(&paths) }
                })
                .await
            {
                Ok(b) => b,
                Err(err) => {
                    let _ = this.update(cx, |s, cx| {
                        if let Some(sp) = s.sprites.iter_mut().find(|sp| sp.id == sprite_id) {
                            sp.status = JobStatus::Failed;
                            sp.error = Some(err);
                        }
                        cx.notify();
                    });
                    return;
                }
            };

            if cancel.load(Ordering::Relaxed) {
                return;
            }

            let _ = this.update(cx, |s, cx| {
                if let Some(sp) = s.sprites.iter_mut().find(|sp| sp.id == sprite_id) {
                    sp.status = JobStatus::Uploading;
                    sp.progress = Some(0.6);
                }
                cx.notify();
            });

            let up_res = cx
                .background_executor()
                .spawn({
                    let backend = backend.clone();
                    let profile = profile.clone();
                    let runtime = runtime.clone();
                    let key = sprite.key.clone();
                    async move {
                        let client = runtime.block_on(backend.client_for(&profile))?;
                        runtime.block_on(client.upload(&key, sprite_bytes))
                    }
                })
                .await;

            if cancel.load(Ordering::Relaxed) {
                return;
            }

            let _ = this.update(cx, |s, cx| {
                if let Some(sp) = s.sprites.iter_mut().find(|sp| sp.id == sprite_id) {
                    match up_res {
                        Ok(()) => {
                            sp.status = JobStatus::Done;
                            sp.progress = Some(1.0);
                            sp.error = None;
                            let asset = AssetSprite {
                                name: format!("sprite-batch-{}.svg", sp.batch_id),
                                key: sp.key.clone(),
                                symbol_count: sp.source_svgs.len(),
                                batch_label: format!("Batch #{}", sp.batch_id),
                            };
                            let dest_id = sp.destination_id;
                            s.assets_by_bucket
                                .entry(dest_id)
                                .or_default()
                                .sprites
                                .insert(0, asset);
                        }
                        Err(err) => {
                            sp.status = JobStatus::Failed;
                            sp.error = Some(err);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn record_completed_job(&mut self, job: &FileJob) {
        let entry = self
            .assets_by_bucket
            .entry(job.destination_id)
            .or_default();
        if entry.originals.iter().any(|o| o.key == job.original_key) {
            return;
        }
        entry.originals.insert(
            0,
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
        );
    }

    pub fn toggle_expand(&mut self, job_id: u64) {
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == job_id) {
            job.expanded = !job.expanded;
        }
    }

    pub fn retry_job(&mut self, job_id: u64, cx: &mut Context<Self>) {
        let mut needs_run = false;
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == job_id) {
            if job.original_status == JobStatus::Failed
                || job.original_status == JobStatus::Cancelled
            {
                job.original_status = JobStatus::Queued;
                job.original_progress = Some(0.0);
                job.original_error = None;
                needs_run = true;
            }
            for d in &mut job.derivatives {
                if d.status == JobStatus::Failed || d.status == JobStatus::Cancelled {
                    d.status = JobStatus::Queued;
                    d.progress = Some(0.0);
                    d.error = None;
                    needs_run = true;
                }
            }
        }
        if needs_run {
            cx.notify();
            self.spawn_file_job(job_id, cx);
        }
    }

    pub fn retry_output(&mut self, job_id: u64, output_id: u64, cx: &mut Context<Self>) {
        let mut needs_run = false;
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == job_id) {
            if let Some(d) = job.derivatives.iter_mut().find(|d| d.id == output_id) {
                if d.status == JobStatus::Failed || d.status == JobStatus::Cancelled {
                    d.status = JobStatus::Queued;
                    d.progress = Some(0.0);
                    d.error = None;
                    needs_run = true;
                }
            }
        }
        if needs_run {
            cx.notify();
            self.spawn_single_derivative(job_id, output_id, cx);
        }
    }

    pub fn cancel_job(&mut self, job_id: u64) {
        if let Some(flag) = self.job_cancels.get(&job_id) {
            flag.store(true, Ordering::Relaxed);
        }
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

    pub fn retry_sprite(&mut self, sprite_id: u64, cx: &mut Context<Self>) {
        let mut needs_run = false;
        if let Some(sprite) = self.sprites.iter_mut().find(|s| s.id == sprite_id) {
            if sprite.status == JobStatus::Failed || sprite.status == JobStatus::Cancelled {
                sprite.status = JobStatus::Queued;
                sprite.progress = None;
                sprite.error = None;
                needs_run = true;
            }
        }
        if needs_run {
            cx.notify();
            self.spawn_sprite_job(sprite_id, cx);
        }
    }

    pub fn cancel_sprite(&mut self, sprite_id: u64) {
        if let Some(flag) = self.sprite_cancels.get(&sprite_id) {
            flag.store(true, Ordering::Relaxed);
        }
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

    pub fn add_bucket(&mut self) {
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
            access_key_id: String::new(),
            secret_key: String::new(),
            secret_masked: "(not set)".into(),
            session_token: None,
            is_default: false,
            last_test: None,
        });
        self.assets_by_bucket.insert(id, BucketAssets::default());
        self.editing_bucket_id = Some(id);
    }

    pub fn test_bucket_connection(&mut self, bucket_id: u64, cx: &mut Context<Self>) {
        let Some(profile) = self.bucket_by_id(bucket_id).cloned() else {
            return;
        };
        if let Some(b) = self.buckets.iter_mut().find(|b| b.id == bucket_id) {
            b.last_test = Some(TestOutcome::Testing);
        }
        cx.notify();

        let backend = self.backend.clone();
        let runtime = self.runtime.clone();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let start = Instant::now();
                    let client = match runtime.block_on(backend.client_for(&profile)) {
                        Ok(c) => c,
                        Err(e) => return TestOutcome::Failed(e),
                    };
                    let prefix = profile.prefix.as_deref().unwrap_or("");
                    match runtime.block_on(client.list_objects(prefix)) {
                        Ok(keys) => {
                            let ms = start.elapsed().as_millis();
                            TestOutcome::Ok(format!(
                                "Connected ({ms} ms · {} objects)",
                                keys.len()
                            ))
                        }
                        Err(e) => TestOutcome::Failed(e),
                    }
                })
                .await;

            let _ = this.update(cx, |s, cx| {
                if let Some(b) = s.buckets.iter_mut().find(|b| b.id == bucket_id) {
                    b.last_test = Some(outcome);
                }
                cx.notify();
            });
        })
        .detach();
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
                b.session_token = Some("STS_SESSION_TOKEN".into());
            }
        }
    }

    pub fn refresh_assets(&mut self, cx: &mut Context<Self>) {
        let profile = self.selected_bucket().clone();
        let bucket_id = profile.id;
        let backend = self.backend.clone();
        let runtime = self.runtime.clone();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let client = runtime.block_on(backend.client_for(&profile))?;
                    let prefix = profile.prefix.as_deref().unwrap_or("");
                    let keys = runtime.block_on(client.list_objects(prefix))?;
                    Ok::<BucketAssets, String>(parse_bucket_assets(keys, profile.prefix.as_deref()))
                })
                .await;

            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok(assets) => {
                        s.assets_by_bucket.insert(bucket_id, assets);
                    }
                    Err(err) => {
                        let entry = s.assets_by_bucket.entry(bucket_id).or_default();
                        entry.load_error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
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
}

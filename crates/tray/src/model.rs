use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileKind {
    Ordinary,
    Raster,
    Svg,
}

impl FileKind {
    pub fn from_path(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();

        match ext.as_str() {
            "svg" => Self::Svg,
            "png" | "jpg" | "jpeg" | "webp" | "avif" | "gif" | "bmp" | "tif" | "tiff" => {
                Self::Raster
            }
            _ => Self::Ordinary,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Ordinary => "File",
            Self::Raster => "Raster",
            Self::Svg => "SVG",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobStatus {
    Queued,
    Preparing,
    Uploading,
    Done,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Preparing => "Preparing",
            Self::Uploading => "Uploading",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Preparing | Self::Uploading)
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

#[derive(Clone, Debug)]
pub struct OutputItem {
    pub id: u64,
    pub label: String,
    pub width: u32,
    pub format: String,
    pub key: String,
    pub status: JobStatus,
    /// `None` renders an indeterminate progress indicator.
    pub progress: Option<f32>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FileJob {
    pub id: u64,
    pub batch_id: u64,
    pub file_name: String,
    pub file_path: PathBuf,
    pub kind: FileKind,
    pub destination_id: u64,
    pub destination_name: String,
    pub destination_bucket: String,
    pub destination_prefix: Option<String>,
    pub original_key: String,
    pub original_status: JobStatus,
    pub original_progress: Option<f32>,
    pub original_error: Option<String>,
    pub derivatives: Vec<OutputItem>,
    pub expanded: bool,
}

impl FileJob {
    /// A row is Done only when its original AND all derivatives are Done.
    pub fn overall_status(&self) -> JobStatus {
        let all_statuses = std::iter::once(self.original_status)
            .chain(self.derivatives.iter().map(|d| d.status))
            .collect::<Vec<_>>();

        if all_statuses.iter().all(|&s| s == JobStatus::Done) {
            return JobStatus::Done;
        }
        if all_statuses.iter().any(|&s| s == JobStatus::Uploading) {
            return JobStatus::Uploading;
        }
        if all_statuses.iter().any(|&s| s == JobStatus::Preparing) {
            return JobStatus::Preparing;
        }
        if all_statuses.iter().any(|&s| s == JobStatus::Queued) {
            return JobStatus::Queued;
        }
        if all_statuses.iter().any(|&s| s == JobStatus::Failed) {
            return JobStatus::Failed;
        }
        JobStatus::Cancelled
    }

    pub fn has_failure(&self) -> bool {
        self.original_status == JobStatus::Failed
            || self
                .derivatives
                .iter()
                .any(|d| d.status == JobStatus::Failed)
    }

    pub fn original_succeeded_but_derivative_failed(&self) -> bool {
        self.original_status == JobStatus::Done
            && self
                .derivatives
                .iter()
                .any(|d| d.status == JobStatus::Failed)
    }

    pub fn has_pending_or_active(&self) -> bool {
        self.original_status.is_active() || self.derivatives.iter().any(|d| d.status.is_active())
    }

    pub fn overall_progress(&self) -> Option<f32> {
        let mut sum = 0.0f32;
        let mut count = 0usize;

        match self.original_progress {
            Some(p) => {
                sum += p;
                count += 1;
            }
            None if self.original_status.is_active() => return None,
            None => {}
        }

        for d in &self.derivatives {
            match d.progress {
                Some(p) => {
                    sum += p;
                    count += 1;
                }
                None if d.status.is_active() => return None,
                None => {}
            }
        }

        if count == 0 {
            None
        } else {
            Some((sum / count as f32).clamp(0.0, 1.0))
        }
    }

    pub fn destination_display(&self) -> String {
        match &self.destination_prefix {
            Some(prefix) if !prefix.is_empty() => {
                format!(
                    "{} ({}/{})",
                    self.destination_name,
                    self.destination_bucket,
                    prefix.trim_end_matches('/')
                )
            }
            _ => format!("{} ({})", self.destination_name, self.destination_bucket),
        }
    }
}

#[derive(Clone, Debug)]
pub struct BatchSpriteJob {
    pub id: u64,
    pub batch_id: u64,
    pub source_svgs: Vec<String>,
    pub source_svg_paths: Vec<PathBuf>,
    pub destination_id: u64,
    pub destination_name: String,
    pub destination_bucket: String,
    pub destination_prefix: Option<String>,
    pub key: String,
    pub status: JobStatus,
    pub progress: Option<f32>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TestOutcome {
    Testing,
    Ok(String),
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct BucketProfile {
    pub id: u64,
    pub name: String,
    pub bucket_name: String,
    pub prefix: Option<String>,
    pub region: String,
    pub endpoint: Option<String>,
    pub access_key_id: String,
    pub secret_key: String,
    pub secret_masked: String,
    pub session_token: Option<String>,
    pub is_default: bool,
    pub last_test: Option<TestOutcome>,
}

impl BucketProfile {
    pub fn key_for(&self, relative: &str) -> String {
        match &self.prefix {
            Some(p) if !p.trim().is_empty() => {
                format!(
                    "{}/{}",
                    p.trim().trim_matches('/'),
                    relative.trim_start_matches('/')
                )
            }
            _ => relative.trim_start_matches('/').to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct AssetVariant {
    pub label: String,
    pub key: String,
    pub size_label: String,
}

#[derive(Clone, Debug)]
pub struct AssetOriginal {
    pub name: String,
    pub kind: FileKind,
    pub key: String,
    pub size_label: String,
    pub variants: Vec<AssetVariant>,
}

#[derive(Clone, Debug)]
pub struct AssetSprite {
    pub name: String,
    pub key: String,
    pub symbol_count: usize,
    pub batch_label: String,
}

#[derive(Clone, Debug, Default)]
pub struct BucketAssets {
    pub originals: Vec<AssetOriginal>,
    pub sprites: Vec<AssetSprite>,
    pub load_error: Option<String>,
}

pub const RASTER_PRESET_WIDTHS: [u32; 3] = [480, 960, 1440];

/// Build the responsive AVIF/WebP derivative list for a raster image,
/// skipping widths >= `source_width` (no upscaling).
pub fn build_raster_derivatives(
    base_name: &str,
    bucket: &BucketProfile,
    source_width: u32,
    next_id: &mut u64,
) -> Vec<OutputItem> {
    let mut items = Vec::new();

    for width in RASTER_PRESET_WIDTHS {
        if width >= source_width {
            continue;
        }
        for fmt in ["avif", "webp"] {
            *next_id += 1;
            let label = format!("{width}w.{fmt}");
            let key = bucket.key_for(&format!(
                "derivatives/{base_name}/{base_name}-{width}w.{fmt}"
            ));
            items.push(OutputItem {
                id: *next_id,
                label,
                width,
                format: fmt.to_string(),
                key,
                status: JobStatus::Queued,
                progress: Some(0.0),
                error: None,
            });
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_file_kinds() {
        assert_eq!(
            FileKind::from_path(Path::new("report.pdf")),
            FileKind::Ordinary
        );
        assert_eq!(FileKind::from_path(Path::new("hero.PNG")), FileKind::Raster);
        assert_eq!(FileKind::from_path(Path::new("icon.svg")), FileKind::Svg);
    }

    #[test]
    fn raster_derivatives_skip_upscaling() {
        let bucket = BucketProfile {
            id: 1,
            name: "Test".into(),
            bucket_name: "b".into(),
            prefix: Some("uploads".into()),
            region: "auto".into(),
            endpoint: None,
            access_key_id: "DUMMY".into(),
            secret_key: "SECRET".into(),
            secret_masked: "••••".into(),
            session_token: None,
            is_default: true,
            last_test: None,
        };
        let mut id = 0;
        let small = build_raster_derivatives("thumb", &bucket, 800, &mut id);
        assert_eq!(small.len(), 2); // only 480w avif + webp
        assert_eq!(small[0].label, "480w.avif");
        assert_eq!(small[1].label, "480w.webp");

        let large = build_raster_derivatives("hero", &bucket, 2400, &mut id);
        assert_eq!(large.len(), 6); // 480, 960, 1440 x (avif, webp)
    }

    #[test]
    fn job_is_done_only_when_original_and_all_derivatives_finish() {
        let mut job = FileJob {
            id: 1,
            batch_id: 1,
            file_name: "hero.png".into(),
            file_path: PathBuf::from("/tmp/hero.png"),
            kind: FileKind::Raster,
            destination_id: 1,
            destination_name: "Blog".into(),
            destination_bucket: "blog".into(),
            destination_prefix: None,
            original_key: "originals/hero.png".into(),
            original_status: JobStatus::Done,
            original_progress: Some(1.0),
            original_error: None,
            derivatives: vec![OutputItem {
                id: 2,
                label: "480w.webp".into(),
                width: 480,
                format: "webp".into(),
                key: "derivatives/hero/hero-480w.webp".into(),
                status: JobStatus::Failed,
                progress: Some(0.5),
                error: Some("Encoder timeout".into()),
            }],
            expanded: false,
        };
        assert_eq!(job.overall_status(), JobStatus::Failed);
        assert!(job.original_succeeded_but_derivative_failed());

        job.derivatives[0].status = JobStatus::Done;
        assert_eq!(job.overall_status(), JobStatus::Done);
    }
}

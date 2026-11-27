use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::errors::{Error, Result};

pub const DEFAULT_DIR: &str = ".images";
pub const PROCESSED_DIR: &str = "processed";
pub const FAILED_DIR: &str = "failed";
pub const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "avif", "tiff", "bmp"];

pub struct ImageFolder {
    pub root: PathBuf,
}

#[derive(Debug, Clone)]
pub struct ImageEntry {
    pub path: PathBuf,
    pub size: u64,
    pub extension: String,
}

impl ImageFolder {
    #[must_use]
    pub const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Ensure the root, processed, and failed directories exist.
    ///
    /// # Errors
    ///
    /// Returns an error if any path exists but is not a directory, or if a
    /// directory cannot be created.
    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [
            &self.root,
            &self.root.join(PROCESSED_DIR),
            &self.root.join(FAILED_DIR),
        ] {
            if dir.exists() && !dir.is_dir() {
                return Err(Error::IoError(format!(
                    "Path exists but is not a directory: {}",
                    dir.display()
                )));
            }
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    /// Scan the folder for image files, skipping hidden files and subdirectories.
    ///
    /// # Errors
    ///
    /// Returns an error if the root directory cannot be read.
    pub fn scan(&self) -> Result<Vec<PathBuf>> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&self.root)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let file_name = path
                .file_name()
                .is_none_or(|n| n.to_string_lossy().starts_with('.'));
            if file_name {
                continue;
            }
            if is_image_file(&path) {
                files.push(path);
            }
        }
        files.sort();
        Ok(files)
    }

    /// Scan the folder and return image entries with size and extension details.
    ///
    /// # Errors
    ///
    /// Returns an error if the directory cannot be read or file metadata cannot
    /// be retrieved.
    pub fn scan_with_details(&self) -> Result<Vec<ImageEntry>> {
        let mut entries = Vec::new();
        for path in self.scan()? {
            let metadata = std::fs::metadata(&path)?;
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            entries.push(ImageEntry {
                path,
                size: metadata.len(),
                extension: ext,
            });
        }
        Ok(entries)
    }

    /// Move a file into the processed directory with a timestamped name.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be renamed.
    pub fn move_to_processed(&self, path: &Path) -> Result<PathBuf> {
        let dest = timestamped_dest(path, &self.root.join(PROCESSED_DIR));
        std::fs::rename(path, &dest)?;
        Ok(dest)
    }

    /// Move a file into the failed directory, writing an error sidecar file.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be renamed or the error sidecar
    /// cannot be written.
    pub fn move_to_failed(&self, path: &Path, error: &str) -> Result<PathBuf> {
        let dest = timestamped_dest(path, &self.root.join(FAILED_DIR));
        std::fs::rename(path, &dest)?;
        let error_path = dest.with_extension("error");
        std::fs::write(&error_path, error)?;
        Ok(dest)
    }
}

#[must_use]
pub fn is_image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

fn timestamp_suffix() -> String {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = d.as_secs();

    let days = total_secs / 86400;
    let day_secs = total_secs % 86400;

    let hour = day_secs / 3600;
    let minute = (day_secs % 3600) / 60;
    let second = day_secs % 60;

    // Civil date from days since epoch (algorithm by Howard Hinnant)
    let era = days / 146_097;
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };

    format!("{y:04}{m:02}{d:02}_{hour:02}{minute:02}{second:02}")
}

fn timestamped_dest(path: &Path, dest_dir: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let ts = timestamp_suffix();
    let new_name = format!("{}_{}{}", stem.to_string_lossy(), ts, ext);
    dest_dir.join(&new_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_ensure_dirs_creates_dirs() {
        let dir = tempdir().expect("failed to create temp dir");
        let root = dir.path().join(DEFAULT_DIR);
        let folder = ImageFolder::new(root.clone());
        folder.ensure_dirs().expect("failed to ensure dirs");
        assert!(root.exists());
        assert!(root.join(PROCESSED_DIR).exists());
        assert!(root.join(FAILED_DIR).exists());
    }

    #[test]
    fn test_ensure_dirs_idempotent() {
        let dir = tempdir().expect("failed to create temp dir");
        let root = dir.path().join(DEFAULT_DIR);
        let folder = ImageFolder::new(root.clone());
        folder.ensure_dirs().expect("failed to ensure dirs");
        folder.ensure_dirs().expect("failed to ensure dirs");
        assert!(root.exists());
    }

    #[test]
    fn test_ensure_dirs_errors_on_file() {
        let dir = tempdir().expect("failed to create temp dir");
        let root = dir.path().join(DEFAULT_DIR);
        std::fs::write(&root, "not a dir").expect("failed to write test file");
        let folder = ImageFolder::new(root);
        let result = folder.ensure_dirs();
        assert!(result.is_err());
    }

    #[test]
    fn test_scan_returns_only_image_files() {
        let dir = tempdir().expect("failed to create temp dir");
        let root = dir.path().join(DEFAULT_DIR);
        let folder = ImageFolder::new(root.clone());
        folder.ensure_dirs().expect("failed to ensure dirs");

        // Create image files
        std::fs::write(root.join("photo1.jpg"), "data").expect("failed to write test file");
        std::fs::write(root.join("photo2.png"), "data").expect("failed to write test file");
        // Create non-image file
        std::fs::write(root.join("readme.txt"), "data").expect("failed to write test file");
        // Create hidden file
        std::fs::write(root.join(".hidden.jpg"), "data").expect("failed to write test file");

        let files = folder.scan().expect("failed to scan folder");
        assert_eq!(files.len(), 2);
        assert!(files.contains(&root.join("photo1.jpg")));
        assert!(files.contains(&root.join("photo2.png")));
    }

    #[test]
    fn test_scan_excludes_processed_and_failed() {
        let dir = tempdir().expect("failed to create temp dir");
        let root = dir.path().join(DEFAULT_DIR);
        let folder = ImageFolder::new(root.clone());
        folder.ensure_dirs().expect("failed to ensure dirs");

        // Place files in processed/ and failed/ subdirs
        std::fs::write(root.join(PROCESSED_DIR).join("done.jpg"), "data")
            .expect("failed to write test file");
        std::fs::write(root.join(FAILED_DIR).join("bad.jpg"), "data")
            .expect("failed to write test file");

        // Place a file in root
        std::fs::write(root.join("root.jpg"), "data").expect("failed to write test file");

        let files = folder.scan().expect("failed to scan folder");
        assert_eq!(files.len(), 1);
        assert!(files.contains(&root.join("root.jpg")));
    }

    #[test]
    fn test_scan_empty_folder() {
        let dir = tempdir().expect("failed to create temp dir");
        let root = dir.path().join(DEFAULT_DIR);
        let folder = ImageFolder::new(root);
        folder.ensure_dirs().expect("failed to ensure dirs");

        let files = folder.scan().expect("failed to scan folder");
        assert!(files.is_empty());
    }

    #[test]
    fn test_move_to_processed() {
        let dir = tempdir().expect("failed to create temp dir");
        let root = dir.path().join(DEFAULT_DIR);
        let folder = ImageFolder::new(root.clone());
        folder.ensure_dirs().expect("failed to ensure dirs");

        let src = root.join("test.jpg");
        std::fs::write(&src, "data").expect("failed to write test file");

        let dest = folder
            .move_to_processed(&src)
            .expect("failed to move file to processed");
        assert!(!src.exists());
        assert!(dest.exists());
        assert!(
            dest.parent()
                .expect("dest should have a parent")
                .ends_with(PROCESSED_DIR)
        );
        // Verify timestamp suffix was appended
        let file_name = dest
            .file_name()
            .expect("file name should exist")
            .to_string_lossy();
        assert!(file_name.starts_with("test_"));
        assert!(file_name.ends_with(".jpg"));
        assert!(file_name.len() > "test_.jpg".len());
    }

    #[test]
    fn test_move_to_failed() {
        let dir = tempdir().expect("failed to create temp dir");
        let root = dir.path().join(DEFAULT_DIR);
        let folder = ImageFolder::new(root.clone());
        folder.ensure_dirs().expect("failed to ensure dirs");

        let src = root.join("test.jpg");
        std::fs::write(&src, "data").expect("failed to write test file");

        let dest = folder
            .move_to_failed(&src, "some error")
            .expect("failed to move file to failed");
        assert!(!src.exists());
        assert!(dest.exists());
        assert!(
            dest.parent()
                .expect("dest should have a parent")
                .ends_with(FAILED_DIR)
        );

        // Verify error sidecar file
        let error_path = dest.with_extension("error");
        assert!(error_path.exists());
        let error_content =
            std::fs::read_to_string(error_path).expect("failed to read error sidecar");
        assert_eq!(error_content, "some error");
    }

    #[test]
    fn test_is_image_file_true() {
        assert!(is_image_file(Path::new("photo.jpg")));
        assert!(is_image_file(Path::new("photo.jpeg")));
        assert!(is_image_file(Path::new("photo.png")));
        assert!(is_image_file(Path::new("photo.webp")));
        assert!(is_image_file(Path::new("photo.avif")));
        assert!(is_image_file(Path::new("photo.tiff")));
        assert!(is_image_file(Path::new("photo.bmp")));
        assert!(is_image_file(Path::new("photo.JPG")));
    }

    #[test]
    fn test_is_image_file_false() {
        assert!(!is_image_file(Path::new("photo.txt")));
        assert!(!is_image_file(Path::new("photo.pdf")));
        assert!(!is_image_file(Path::new("photo")));
        assert!(!is_image_file(Path::new("")));
    }

    #[test]
    fn test_scan_with_details() {
        let dir = tempdir().expect("failed to create temp dir");
        let root = dir.path().join(DEFAULT_DIR);
        let folder = ImageFolder::new(root.clone());
        folder.ensure_dirs().expect("failed to ensure dirs");

        std::fs::write(root.join("test.jpg"), "hello world").expect("failed to write test file");

        let entries = folder
            .scan_with_details()
            .expect("failed to scan folder with details");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, root.join("test.jpg"));
        assert_eq!(entries[0].size, 11);
        assert_eq!(entries[0].extension, "jpg");
    }
}

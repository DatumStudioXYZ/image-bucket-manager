use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use crate::bucket_client::BucketClient;
use crate::errors::Result;

pub const TEXT_EXTENSIONS: &[&str] = &[
    "md",
    "txt",
    "html",
    "htm",
    "xml",
    "json",
    "yaml",
    "yml",
    "toml",
    "rst",
    "adoc",
    "asciidoc",
    "org",
    "wiki",
    "tex",
    "rs",
    "py",
    "js",
    "ts",
    "jsx",
    "tsx",
    "svelte",
    "css",
    "scss",
    "less",
    "sh",
    "bash",
    "zsh",
    "fish",
    "cfg",
    "conf",
    "ini",
    "env",
    "gitignore",
    "dockerfile",
    "Makefile",
    "cmake",
    "gradle",
];

pub const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "tiff", "ico", "svg", "woff", "woff2",
    "ttf", "eot", "otf", "pdf", "doc", "docx", "xls", "xlsx", "zip", "tar", "gz", "bz2", "xz",
    "zst", "7z", "rar", "exe", "dll", "so", "dylib", "wasm", "o", "bin", "dat", "db", "sqlite",
    "parquet", "pickle", "npy", "npz",
];

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".svn",
    ".hg",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".cache",
    "__pycache__",
    "vendor",
    ".venv",
    "venv",
    ".opencode",
];

/// A parsed wiki link: `[[base_name]]`, `[[base_name|size]]`, or `[[base_name|size|format]]`.
#[derive(Debug, Clone)]
pub struct WikiLink {
    pub base_name: String,
    pub size: Option<String>,
    pub format: Option<String>,
}

static WIKI_LINK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[\[([a-zA-Z0-9_\-./]+)(?:\|([a-zA-Z0-9_\-]+))?(?:\|([a-zA-Z0-9_\-]+))?\]\]")
        .expect("valid wiki-link regex")
});

/// Parse wiki links from text content.
pub fn parse_wiki_links(text: &str) -> Vec<WikiLink> {
    WIKI_LINK_RE
        .captures_iter(text)
        .map(|cap| WikiLink {
            base_name: cap[1].to_string(),
            size: cap.get(2).map(|m| m.as_str().to_string()),
            format: cap.get(3).map(|m| m.as_str().to_string()),
        })
        .collect()
}

fn is_safe_base_name(base_name: &str) -> bool {
    if base_name.is_empty() || base_name.contains('\\') {
        return false;
    }
    let path = Path::new(base_name);
    if path.is_absolute() {
        return false;
    }
    path.components()
        .all(|c| matches!(c, Component::Normal(_)))
}

/// Recursively collect text files from the given paths.
pub fn collect_text_files(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            collect_dir(path, &mut files)?;
        } else if path.is_file() && is_text_file(path) {
            files.push(path.clone());
        }
    }
    files.sort();
    files.dedup();
    Ok(files)
}

fn collect_dir(dir: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();

        let is_hidden = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with('.'));

        if path.is_dir() {
            let dir_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if is_hidden && dir_name != ".images" {
                continue;
            }
            if SKIP_DIRS.contains(&dir_name.as_str()) {
                continue;
            }
            collect_dir(&path, files)?;
        } else if path.is_file() && !is_hidden && is_text_file(&path) {
            files.push(path);
        }
    }
    Ok(())
}

fn is_text_file(path: &Path) -> bool {
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let ext_lower = ext.to_lowercase();
        if BINARY_EXTENSIONS.contains(&ext_lower.as_str()) {
            return false;
        }
        if TEXT_EXTENSIONS.contains(&ext_lower.as_str()) {
            return true;
        }
        if ext_lower.len() > 1 && ext_lower.len() < 6 {
            return true;
        }
        false
    } else {
        // No extension — check first bytes for null byte
        let Ok(buf) = std::fs::read(path) else {
            return false;
        };
        if buf.len() > 8192 {
            !buf[..8192].contains(&0)
        } else {
            !buf.contains(&0)
        }
    }
}

/// Results of a wiki-link extraction run.
#[derive(Debug, Default)]
pub struct ExtractSummary {
    pub files_scanned: usize,
    pub links_found: usize,
    pub downloaded: usize,
    pub skipped_cached: usize,
    pub skipped_missing: usize,
    pub errors: Vec<String>,
}

/// Download images referenced by wiki links from S3 to a local directory.
pub async fn download_wiki_images(
    client: &impl BucketClient,
    paths: &[PathBuf],
    preferred_size: &str,
    preferred_format: &str,
    images_dir: &Path,
) -> Result<ExtractSummary> {
    let files = collect_text_files(paths)?;
    let mut summary = ExtractSummary {
        files_scanned: files.len(),
        ..Default::default()
    };

    // Collect all unique wiki links
    let mut links_map: std::collections::BTreeMap<String, WikiLink> =
        std::collections::BTreeMap::new();
    for file in &files {
        let Ok(content) = std::fs::read_to_string(file) else {
            continue;
        };
        let links = parse_wiki_links(&content);
        for link in links {
            links_map.entry(link.base_name.clone()).or_insert(link);
        }
    }
    summary.links_found = links_map.len();

    // Ensure images directory exists
    std::fs::create_dir_all(images_dir)?;

    for (base_name, link) in &links_map {
        if !is_safe_base_name(base_name) {
            summary
                .errors
                .push(format!("{base_name}: invalid path in wiki link"));
            continue;
        }

        let size = link.size.as_deref().unwrap_or(preferred_size);
        let format = link.format.as_deref().unwrap_or(preferred_format);

        // Check if already cached
        let cache_path = images_dir.join(format!("{base_name}.{format}"));
        if cache_path.exists() {
            summary.skipped_cached += 1;
            continue;
        }

        if let Some(parent) = cache_path.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            summary
                .errors
                .push(format!("{base_name}: write error: {e}"));
            continue;
        }

        // Try to download
        let remote_key = format!("{base_name}-{size}.{format}");
        match client.get_object(&remote_key).await {
            Ok(Some(data)) => {
                if let Err(e) = std::fs::write(&cache_path, &data) {
                    summary
                        .errors
                        .push(format!("{base_name}: write error: {e}"));
                } else {
                    summary.downloaded += 1;
                }
            }
            Ok(None) => {
                // Try original format as fallback
                let fallback_key = format!("{base_name}-original.{format}");
                match client.get_object(&fallback_key).await {
                    Ok(Some(data)) => {
                        if let Err(e) = std::fs::write(&cache_path, &data) {
                            summary
                                .errors
                                .push(format!("{base_name}: write error: {e}"));
                        } else {
                            summary.downloaded += 1;
                        }
                    }
                    Ok(None) => {
                        summary.skipped_missing += 1;
                    }
                    Err(e) => {
                        summary.errors.push(format!("{base_name}: {e}"));
                    }
                }
            }
            Err(e) => {
                summary.errors.push(format!("{base_name}: {e}"));
            }
        }
    }

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_basic_link() {
        let links = parse_wiki_links("Hello [[photo]] world");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].base_name, "photo");
        assert!(links[0].size.is_none());
        assert!(links[0].format.is_none());
    }

    #[test]
    fn test_parse_link_with_size() {
        let links = parse_wiki_links("[[photo|large]]");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].base_name, "photo");
        assert_eq!(links[0].size.as_deref(), Some("large"));
        assert!(links[0].format.is_none());
    }

    #[test]
    fn test_parse_link_with_size_and_format() {
        let links = parse_wiki_links("[[photo|large|avif]]");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].base_name, "photo");
        assert_eq!(links[0].size.as_deref(), Some("large"));
        assert_eq!(links[0].format.as_deref(), Some("avif"));
    }

    #[test]
    fn test_parse_multiple_links() {
        let links = parse_wiki_links("[[a]] and [[b|medium]] and [[c|small|webp]]");
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].base_name, "a");
        assert_eq!(links[1].base_name, "b");
        assert_eq!(links[2].base_name, "c");
    }

    #[test]
    fn test_parse_link_with_path() {
        let links = parse_wiki_links("[[images/photo]]");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].base_name, "images/photo");
    }

    #[test]
    fn test_parse_no_links() {
        let links = parse_wiki_links("Just regular text [not a link] and [[invalid");
        assert_eq!(links.len(), 0);
    }

    #[test]
    fn test_is_text_file_by_extension() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let md = dir.path().join("test.md");
        std::fs::write(&md, "# hello").expect("failed to write test file");
        assert!(is_text_file(&md));

        let rs = dir.path().join("test.rs");
        std::fs::write(&rs, "fn main() {}").expect("failed to write test file");
        assert!(is_text_file(&rs));
    }

    #[test]
    fn test_is_text_file_rejects_binary_ext() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let png = dir.path().join("test.png");
        std::fs::write(&png, [0x89, 0x50, 0x4E, 0x47]).expect("failed to write test file");
        assert!(!is_text_file(&png));
    }

    #[test]
    fn test_is_text_file_no_extension() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let noext = dir.path().join("Makefile");
        std::fs::write(&noext, "all:\n\techo hi").expect("failed to write test file");
        assert!(is_text_file(&noext));

        let binary = dir.path().join("binary");
        std::fs::write(&binary, [0u8, 1, 2, 3]).expect("failed to write test file");
        assert!(!is_text_file(&binary));
    }

    #[test]
    fn test_collect_text_files_single_file() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let md = dir.path().join("doc.md");
        std::fs::write(&md, "content").expect("failed to write test file");
        let files =
            collect_text_files(std::slice::from_ref(&md)).expect("failed to collect text files");
        assert_eq!(files, vec![md]);
    }

    #[test]
    fn test_collect_text_files_recursive() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        std::fs::write(dir.path().join("a.md"), "a").expect("failed to write test file");
        std::fs::create_dir(dir.path().join("sub")).expect("failed to create test dir");
        std::fs::write(dir.path().join("sub").join("b.txt"), "b")
            .expect("failed to write test file");
        let files =
            collect_text_files(&[dir.path().to_path_buf()]).expect("failed to collect text files");
        assert_eq!(files.len(), 2);
    }

    #[test]
    fn test_collect_text_files_skips_hidden_and_binary() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        std::fs::write(dir.path().join(".hidden.md"), "secret").expect("failed to write test file");
        std::fs::write(dir.path().join("image.png"), "not-real-png")
            .expect("failed to write test file");
        std::fs::write(dir.path().join("doc.md"), "visible").expect("failed to write test file");
        let files =
            collect_text_files(&[dir.path().to_path_buf()]).expect("failed to collect text files");
        assert_eq!(files.len(), 1);
        assert!(files[0].ends_with("doc.md"));
    }

    #[test]
    fn test_collect_text_files_skips_node_modules() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        std::fs::create_dir_all(dir.path().join("node_modules"))
            .expect("failed to create test dir");
        std::fs::write(dir.path().join("node_modules").join("pkg.md"), "nope")
            .expect("failed to write test file");
        std::fs::write(dir.path().join("root.md"), "yes").expect("failed to write test file");
        let files =
            collect_text_files(&[dir.path().to_path_buf()]).expect("failed to collect text files");
        assert_eq!(files.len(), 1);
        assert!(files[0].ends_with("root.md"));
    }

    #[test]
    fn test_is_safe_base_name() {
        assert!(is_safe_base_name("photo"));
        assert!(is_safe_base_name("images/photo"));
        assert!(!is_safe_base_name(""));
        assert!(!is_safe_base_name("../secret"));
        assert!(!is_safe_base_name("a/../../b"));
        assert!(!is_safe_base_name("/etc/passwd"));
        assert!(!is_safe_base_name("a\\b"));
    }

    #[tokio::test]
    async fn test_download_wiki_images_blocks_traversal_and_creates_nested_dirs() {
        struct MemClient(std::collections::HashMap<String, Vec<u8>>);
        impl BucketClient for MemClient {
            async fn upload(&self, _key: &str, _data: Vec<u8>) -> Result<()> {
                Ok(())
            }
            async fn object_exists(&self, key: &str) -> Result<bool> {
                Ok(self.0.contains_key(key))
            }
            async fn get_object(&self, key: &str) -> Result<Option<Vec<u8>>> {
                Ok(self.0.get(key).cloned())
            }
            async fn delete_object(&self, _key: &str) -> Result<()> {
                Ok(())
            }
            async fn list_objects(&self, _prefix: &str) -> Result<Vec<String>> {
                Ok(self.0.keys().cloned().collect())
            }
            fn bucket(&self) -> &str {
                "test"
            }
        }

        let dir = tempfile::tempdir().expect("temp dir");
        let doc = dir.path().join("note.md");
        std::fs::write(&doc, "[[../escape|original|txt]] [[sub/photo]]").expect("write note");
        let out_dir = dir.path().join("out");

        let mut map = std::collections::HashMap::new();
        map.insert("../escape-original.txt".into(), b"pwned".to_vec());
        map.insert("sub/photo-original.webp".into(), b"imgdata".to_vec());
        let client = MemClient(map);

        let summary = download_wiki_images(&client, &[doc], "original", "webp", &out_dir)
            .await
            .expect("download_wiki_images should succeed");

        assert_eq!(summary.downloaded, 1);
        assert_eq!(summary.errors.len(), 1);
        assert!(summary.errors[0].contains("invalid path"));
        assert!(!dir.path().join("escape.txt").exists());
        assert_eq!(
            std::fs::read(out_dir.join("sub/photo.webp")).expect("nested file"),
            b"imgdata"
        );
    }
}

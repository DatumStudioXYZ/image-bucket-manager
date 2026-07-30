use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use notify::RecursiveMode;
use notify_debouncer_mini::new_debouncer;

use crate::{
    create_aws_s3_client, delete_image, find_in_dir, is_image_file, parse_file, resolve_config,
    upload_image_variants, BucketClient, BucketConfig, CliOverrides, EnvVars, ImageFolder,
    OverridePolicy, ResolvedConfig,
};
use crate::errors::{Error, Result};

#[derive(Parser)]
#[command(name = "im", about = "Upload and manage images in S3-compatible buckets")]
pub struct Cli {
    #[arg(long = "bucket", env = "IMAGE_BUCKET")]
    pub bucket: Option<String>,

    #[arg(long = "access-key", env = "AWS_ACCESS_KEY_ID")]
    pub access_key: Option<String>,

    #[arg(long = "secret-key", env = "AWS_SECRET_ACCESS_KEY")]
    pub secret_key: Option<String>,

    #[arg(long = "region", env = "AWS_REGION")]
    pub region: Option<String>,

    #[arg(long = "endpoint", env = "S3_ENDPOINT")]
    pub endpoint: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Upload images to the bucket
    Add {
        /// One or more image files or directories
        paths: Vec<PathBuf>,
    },
    /// List images in the bucket
    List {
        /// Optional prefix filter
        prefix: Option<String>,
    },
    /// Delete an image and all its variants
    Delete {
        /// Base name of the image to delete
        base_name: String,
    },
    /// Remove an image and all its variants (alias for delete)
    Remove {
        /// Base name of the image to remove
        base_name: String,
    },
    /// Validate and print resolved config from .im.toml + env + CLI flags
    ConfigCheck {
        /// Working directory to scan for .im.toml (default: .images)
        #[arg(long, default_value = ".images")]
        dir: PathBuf,
    },
    /// Preview what would be uploaded without uploading
    DryRun {
        /// Working directory (default: .images)
        #[arg(long, default_value = ".images")]
        dir: PathBuf,
    },
    /// Scan working directory and upload all images
    Run {
        /// Working directory (default: .images)
        #[arg(long, default_value = ".images")]
        dir: PathBuf,
    },
    /// Watch directory for new images and upload them automatically
    Watch {
        /// Working directory (default: .images)
        #[arg(long, default_value = ".images")]
        dir: PathBuf,
    },
}

pub async fn dispatch(cli: &Cli) -> Result<()> {
    match &cli.command {
        Commands::Add { paths } => {
            let config = build_bucket_config(cli);
            run_add(paths, &config).await
        }
        Commands::List { prefix } => {
            let config = build_bucket_config(cli);
            run_list(prefix, &config).await
        }
        Commands::Delete { base_name } | Commands::Remove { base_name } => {
            let config = build_bucket_config(cli);
            run_delete(base_name, &config).await
        }
        Commands::ConfigCheck { dir } => run_config_check(cli, dir).await,
        Commands::DryRun { dir } => run_dry_run(cli, dir).await,
        Commands::Run { dir } => run_run(cli, dir).await,
        Commands::Watch { dir } => run_watch(cli, dir).await,
    }
}

fn build_bucket_config(cli: &Cli) -> BucketConfig {
    BucketConfig::builder()
        .bucket(cli.bucket.as_deref().unwrap_or(""))
        .access_key(cli.access_key.as_deref().unwrap_or(""))
        .secret_key(cli.secret_key.as_deref().unwrap_or(""))
        .region(cli.region.as_deref().unwrap_or("us-east-1"))
        .endpoint_url(cli.endpoint.as_deref().unwrap_or("aws"))
        .build()
}

fn resolve_config_from_cli(cli: &Cli, dir: &Path) -> ResolvedConfig {
    let cli_overrides = CliOverrides {
        bucket: cli.bucket.clone(),
        access_key: cli.access_key.clone(),
        secret_key: cli.secret_key.clone(),
        region: cli.region.clone(),
        endpoint: cli.endpoint.clone(),
        working_dir: Some(dir.to_path_buf()),
    };
    let env = EnvVars::from_env();
    let file_path = find_in_dir(dir);
    let file = file_path.as_ref().and_then(|p| parse_file(p).ok());
    resolve_config(cli_overrides, file, &env)
}

async fn run_add(paths: &[PathBuf], config: &BucketConfig) -> Result<()> {
    let client = create_aws_s3_client(config).await?;

    for path in paths {
        if path.is_dir() {
            let entries = std::fs::read_dir(path)?;
            for entry in entries {
                let entry = entry?;
                let path = entry.path();
                if path.is_file() {
                    upload_image_variants(
                        &path,
                        &client,
                        &[("large", 1024), ("medium", 512)],
                        Some(OverridePolicy::Existing),
                    )
                    .await?;
                    println!("Uploaded: {}", path.display());
                }
            }
        } else if path.is_file() {
            upload_image_variants(
                path,
                &client,
                &[("large", 1024), ("medium", 512)],
                Some(OverridePolicy::Existing),
            )
            .await?;
            println!("Uploaded: {}", path.display());
        }
    }
    Ok(())
}

async fn run_list(prefix: &Option<String>, config: &BucketConfig) -> Result<()> {
    let client = create_aws_s3_client(config).await?;
    let pfx = prefix.as_deref().unwrap_or("");
    let keys = client.list_objects(pfx).await?;

    let mut base_names: Vec<&str> = keys
        .iter()
        .filter(|k| k.ends_with(".json") && *k != "picture.yml")
        .map(|k| k.trim_end_matches(".json"))
        .collect();
    base_names.sort();

    for name in base_names {
        println!("{name}");
    }
    Ok(())
}

async fn run_delete(base_name: &str, config: &BucketConfig) -> Result<()> {
    let client = create_aws_s3_client(config).await?;
    delete_image(&client, base_name).await?;
    println!("Deleted: {base_name}");
    Ok(())
}

async fn run_config_check(cli: &Cli, dir: &Path) -> Result<()> {
    let resolved = resolve_config_from_cli(cli, dir);
    let file_path = find_in_dir(dir);

    println!("Config check for: {}", dir.display());
    println!();
    match file_path {
        Some(ref p) => println!("  .im.toml:  {} (parsed OK)", p.display()),
        None => println!("  .im.toml:  not found"),
    }
    println!();
    println!("Resolved config:");
    println!("  bucket:      {}", resolved.bucket);
    println!("  access_key:  {}", resolved.access_key);
    if !resolved.secret_key.is_empty() {
        println!("  secret_key:  ***");
    } else {
        println!("  secret_key:  (not set)");
    }
    println!("  region:      {}", resolved.region);
    println!("  endpoint:    {}", resolved.endpoint);
    println!("  working_dir: {}", resolved.working_dir.display());
    let sizes_str = resolved
        .sizes
        .iter()
        .map(|(l, w)| format!("{}({})", l, w))
        .collect::<Vec<_>>()
        .join(", ");
    println!("  sizes:       {}", sizes_str);
    if let Some(ai) = &resolved.ai {
        println!("  ai:");
        println!("    provider:         {:?}", ai.provider);
        println!(
            "    api_key:          {}",
            if ai.api_key.is_empty() {
                "(not set)"
            } else {
                "***"
            }
        );
        println!("    remove_sensitive: {}", ai.remove_sensitive);
        println!("    keywords:         {:?}", ai.keywords);
        println!("    describe:         {}", ai.describe);
    } else {
        println!("  ai:           (not configured)");
    }

    Ok(())
}

async fn run_dry_run(cli: &Cli, dir: &Path) -> Result<()> {
    let resolved = resolve_config_from_cli(cli, dir);
    let folder = ImageFolder::new(dir.to_path_buf());

    if !dir.exists() {
        println!("Warning: {} does not exist", dir.display());
    }

    let entries = folder.scan_with_details()?;

    println!("Dry run for: {}", dir.display());
    println!();

    let sizes_str = resolved
        .sizes
        .iter()
        .map(|(l, w)| format!("{}({})", l, w))
        .collect::<Vec<_>>()
        .join(", ");
    println!(
        "Config: bucket={} region={} sizes=[{}]",
        resolved.bucket, resolved.region, sizes_str
    );

    if let Some(ai) = &resolved.ai {
        let removal = if ai.remove_sensitive { "on" } else { "off" };
        let describe = if ai.describe { "on" } else { "off" };
        println!(
            "AI: removal={}, describe={}, keywords={:?}",
            removal, describe, ai.keywords
        );
    }

    if entries.is_empty() {
        println!();
        println!("No files to upload.");
        return Ok(());
    }

    println!();
    println!("Files to upload:");

    let mut total_bytes = 0u64;

    for entry in &entries {
        let file_name = entry
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();

        let dimensions = image::image_dimensions(&entry.path).ok();
        let (width, height) = dimensions.unwrap_or((0, 0));

        let sizes = applicable_sizes(width, &resolved.sizes);
        let sizes_str = sizes.join(", ");

        println!(
            "  {}      ({} ({}x{})) → {}",
            file_name,
            format_size(entry.size),
            width,
            height,
            sizes_str,
        );

        total_bytes += entry.size;
    }

    println!();
    println!("Total: {} files, {}", entries.len(), format_size(total_bytes));

    Ok(())
}

async fn run_run(cli: &Cli, dir: &Path) -> Result<()> {
    let resolved = resolve_config_from_cli(cli, dir);
    let bucket_config = resolved.to_bucket_config();
    let client = create_aws_s3_client(&bucket_config).await?;

    let folder = ImageFolder::new(dir.to_path_buf());
    folder.ensure_dirs()?;

    let entries = folder.scan_with_details()?;

    if entries.is_empty() {
        println!("Nothing to upload");
        return Ok(());
    }

    let sizes: Vec<(&str, u32)> = resolved
        .sizes
        .iter()
        .map(|(l, w)| (l.as_str(), *w))
        .collect();

    let mut uploaded = 0u32;
    let mut failed = 0u32;

    for entry in &entries {
        let file_name = entry
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();

        match upload_image_variants(&entry.path, &client, &sizes, Some(OverridePolicy::Existing))
            .await
        {
            Ok(_) => {
                folder.move_to_processed(&entry.path)?;
                println!("  ✓ {} → processed/", file_name);
                uploaded += 1;
            }
            Err(e) => {
                folder.move_to_failed(&entry.path, &e.to_string())?;
                println!("  ✗ {} → failed/: {}", file_name, e);
                failed += 1;
            }
        }
    }

    println!();
    println!("Uploaded {}, failed {}", uploaded, failed);

    Ok(())
}

async fn run_watch(cli: &Cli, dir: &Path) -> Result<()> {
    let resolved = resolve_config_from_cli(cli, dir);
    let bucket_config = resolved.to_bucket_config();
    let client = create_aws_s3_client(&bucket_config).await?;
    let folder = ImageFolder::new(dir.to_path_buf());
    folder.ensure_dirs()?;

    let sizes: Vec<(String, u32)> = resolved.sizes.clone();
    let dir_owned = dir.to_path_buf();

    println!("Watching {} for new images...", dir.display());
    println!("Press Ctrl+C to stop.");

    // Initial scan for files already present
    let entries = folder.scan_with_details()?;
    if !entries.is_empty() {
        println!("Uploading {} existing file(s):", entries.len());
        let sizes_ref: Vec<(&str, u32)> = sizes.iter().map(|(l, w)| (l.as_str(), *w)).collect();
        for entry in &entries {
            let file_name = entry
                .path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            match upload_image_variants(
                &entry.path,
                &client,
                &sizes_ref,
                Some(OverridePolicy::Existing),
            )
            .await
            {
                Ok(_) => {
                    folder.move_to_processed(&entry.path)?;
                    println!("  ✓ {} → processed/", file_name);
                }
                Err(e) => {
                    folder.move_to_failed(&entry.path, &e.to_string())?;
                    println!("  ✗ {} → failed/: {}", file_name, e);
                }
            }
        }
    }

    // Set up file watcher
    let (tx, rx) = std::sync::mpsc::channel();
    let mut debouncer = new_debouncer(std::time::Duration::from_secs(2), tx)
        .map_err(|e| Error::Other(format!("Failed to create debouncer: {e}")))?;

    debouncer
        .watcher()
        .watch(&dir_owned, RecursiveMode::NonRecursive)
        .map_err(|e| Error::Other(format!("Failed to watch {}: {e}", dir_owned.display())))?;

    let handle = tokio::runtime::Handle::current();

    tokio::task::spawn_blocking(move || {
        let sizes_ref: Vec<(&str, u32)> = sizes.iter().map(|(l, w)| (l.as_str(), *w)).collect();

        for result in rx {
            let events = match result {
                Ok(events) => events,
                Err(e) => {
                    eprintln!("Watch error: {e}");
                    continue;
                }
            };

            let mut files: Vec<PathBuf> = Vec::new();
            for event in &events {
                let path = &event.path;
                if !is_image_file(path) {
                    continue;
                }
                if path.parent().is_some_and(|p| p != dir_owned) {
                    continue;
                }
                if !files.contains(path) {
                    files.push(path.clone());
                }
            }

            for path in &files {
                let file_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();

                match handle.block_on(upload_image_variants(
                    path,
                    &client,
                    &sizes_ref,
                    Some(OverridePolicy::Existing),
                )) {
                    Ok(_) => {
                        let _ = folder.move_to_processed(path);
                        println!("  ✓ {} → processed/", file_name);
                    }
                    Err(e) => {
                        let _ = folder.move_to_failed(path, &e.to_string());
                        println!("  ✗ {} → failed/: {}", file_name, e);
                    }
                }
            }
        }
    })
    .await
    .map_err(|e| Error::Other(format!("Watcher task failed: {e}")))?;

    Ok(())
}

fn applicable_sizes(original_width: u32, sizes: &[(String, u32)]) -> Vec<String> {
    let mut result = vec!["original".to_string()];
    for (label, target_width) in sizes {
        if original_width > *target_width {
            result.push(label.clone());
        }
    }
    result
}

fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    if bytes as f64 >= MB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else {
        format!("{:.1} KB", bytes as f64 / KB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_size_kb() {
        assert_eq!(format_size(500), "0.5 KB");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(2048), "2.0 KB");
    }

    #[test]
    fn test_format_size_mb() {
        assert_eq!(format_size(1048576), "1.0 MB");
        assert_eq!(format_size(2097152), "2.0 MB");
    }

    #[test]
    fn test_applicable_sizes_none() {
        let sizes = vec![("large".to_string(), 1024)];
        let result = applicable_sizes(800, &sizes);
        assert_eq!(result, vec!["original"]);
    }

    #[test]
    fn test_applicable_sizes_some() {
        let sizes = vec![
            ("large".to_string(), 1024),
            ("medium".to_string(), 512),
        ];
        let result = applicable_sizes(2000, &sizes);
        assert_eq!(result, vec!["original", "large", "medium"]);
    }

    #[test]
    fn test_applicable_sizes_exact() {
        // 1024 == target_width, should be excluded (must be >)
        let sizes = vec![("large".to_string(), 1024)];
        let result = applicable_sizes(1024, &sizes);
        assert_eq!(result, vec!["original"]);
    }

    #[tokio::test]
    async fn test_dry_run_empty_dir() {
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli {
            bucket: None,
            access_key: None,
            secret_key: None,
            region: None,
            endpoint: None,
            command: Commands::DryRun { dir: dir.path().to_path_buf() },
        };
        let result = dispatch(&cli).await;
        assert!(result.is_ok());
    }
}

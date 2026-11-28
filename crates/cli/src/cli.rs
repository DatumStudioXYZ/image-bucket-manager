use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use clap::{Parser, Subcommand};
use notify::RecursiveMode;
use notify_debouncer_mini::new_debouncer;
use tokio::task::JoinSet;

use crate::{
    BucketClient, BucketConfig, CliOverrides, EnvVars, Error, ImageFolder, OverridePolicy,
    ResolvedConfig, Result, create_aws_s3_client, delete_image, extract, find_in_dir,
    is_image_file, parse_file, resolve_config, run_init, upload_image_variants,
};
use image_bucket_svg::{RunOpts, process_with_opts, watch_with_opts};

#[derive(Parser)]
#[command(
    name = "im",
    version,
    about = "Upload and manage images in S3-compatible buckets"
)]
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
    /// Interactively create a .im.toml configuration file
    Init,
    /// Extract images referenced by wiki links from text files
    Extract {
        /// Files or directories to scan (default: current directory)
        paths: Vec<PathBuf>,
        /// Preferred size variant (default: "original")
        #[arg(short, long, default_value = "original")]
        size: String,
        /// Preferred format (default: "webp")
        #[arg(short, long, default_value = "webp")]
        format: String,
        /// Output directory for downloaded images (default: .images)
        #[arg(short, long, default_value = ".images")]
        output: PathBuf,
    },
    /// Generate and watch SVG sprite sheets
    Sprite {
        #[command(subcommand)]
        command: SpriteCommands,
    },
}

#[derive(Subcommand)]
pub enum SpriteCommands {
    /// Build an SVG sprite sheet from a directory of SVG files
    Build {
        /// Directory containing input .svg files
        #[arg(short, long, default_value = "svgs")]
        directory: String,
        /// Output sprite sheet file path
        #[arg(short, long, default_value = "sprite.svg")]
        file: String,
        /// Parse/validate without writing output files
        #[arg(long)]
        dry_run: bool,
        /// Treat warnings as errors
        #[arg(long)]
        fail_on_warn: bool,
        /// Suppress non-error output
        #[arg(long)]
        quiet: bool,
        /// Increase verbosity
        #[arg(long)]
        verbose: bool,
        /// Upload the generated sprite sheet to the configured S3 bucket
        #[arg(long)]
        upload: bool,
        /// S3 object key when uploading (defaults to the output filename)
        #[arg(long)]
        key: Option<String>,
    },
    /// Watch a directory of SVG files and rebuild the sprite sheet on changes
    Watch {
        /// Directory containing input .svg files
        #[arg(short, long, default_value = "svgs")]
        directory: String,
        /// Output sprite sheet file path
        #[arg(short, long, default_value = "sprite.svg")]
        file: String,
        /// Use filesystem polling instead of event-based watching
        #[arg(long)]
        poll: bool,
        /// Debounce interval in milliseconds
        #[arg(long, default_value_t = 300)]
        debounce_ms: u64,
        /// Parse/validate without writing output files
        #[arg(long)]
        dry_run: bool,
        /// Treat warnings as errors
        #[arg(long)]
        fail_on_warn: bool,
        /// Suppress non-error output
        #[arg(long)]
        quiet: bool,
        /// Increase verbosity
        #[arg(long)]
        verbose: bool,
    },
}

/// Dispatch the CLI command to its handler.
///
/// # Errors
///
/// Returns an error if the command's underlying operation fails (S3 access,
/// config resolution, upload, download, or file handling).
pub async fn dispatch(cli: &Cli) -> Result<()> {
    match &cli.command {
        Commands::Add { paths } => {
            let resolved = resolve_config_from_cli(cli, Path::new("."))?;
            resolved.validate_s3()?;
            run_add(paths, &resolved).await
        }
        Commands::List { prefix } => {
            let resolved = resolve_config_from_cli(cli, Path::new("."))?;
            resolved.validate_s3()?;
            let config = resolved.to_bucket_config();
            run_list(prefix.as_deref(), &config).await
        }
        Commands::Delete { base_name } | Commands::Remove { base_name } => {
            let resolved = resolve_config_from_cli(cli, Path::new("."))?;
            resolved.validate_s3()?;
            let config = resolved.to_bucket_config();
            run_delete(base_name, &config).await
        }
        Commands::Init => run_init(),
        Commands::ConfigCheck { dir } => run_config_check(cli, dir),
        Commands::DryRun { dir } => run_dry_run(cli, dir),
        Commands::Run { dir } => run_run(cli, dir).await,
        Commands::Watch { dir } => run_watch(cli, dir).await,
        Commands::Extract {
            paths,
            size,
            format,
            output,
        } => {
            let resolved = resolve_config_from_cli(cli, Path::new("."))?;
            resolved.validate_s3()?;
            let config = resolved.to_bucket_config();
            run_extract(paths, size, format, output, &config).await
        }
        Commands::Sprite { command } => run_sprite(cli, command).await,
    }
}

async fn run_sprite(cli: &Cli, command: &SpriteCommands) -> Result<()> {
    match command {
        SpriteCommands::Build {
            directory,
            file,
            dry_run,
            fail_on_warn,
            quiet,
            verbose,
            upload,
            key,
        } => {
            let opts = RunOpts {
                quiet: *quiet,
                verbose: *verbose,
                dry_run: *dry_run,
                fail_on_warn: *fail_on_warn,
                debounce_ms: 300,
                poll: false,
            };
            process_with_opts(directory, file, opts)?;
            if *upload && !*dry_run {
                let resolved = resolve_config_from_cli(cli, Path::new("."))?;
                resolved.validate_s3()?;
                let config = resolved.to_bucket_config();
                let client = create_aws_s3_client(&config).await?;
                let bytes = std::fs::read(file)?;
                let s3_key = key.clone().unwrap_or_else(|| {
                    Path::new(file)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("sprite.svg")
                        .to_string()
                });
                client.upload(&s3_key, bytes).await?;
                if !*quiet {
                    println!("Uploaded sprite: {s3_key}");
                }
            }
            Ok(())
        }
        SpriteCommands::Watch {
            directory,
            file,
            poll,
            debounce_ms,
            dry_run,
            fail_on_warn,
            quiet,
            verbose,
        } => {
            let dir = directory.clone();
            let out = file.clone();
            let opts = RunOpts {
                quiet: *quiet,
                verbose: *verbose,
                dry_run: *dry_run,
                fail_on_warn: *fail_on_warn,
                debounce_ms: *debounce_ms,
                poll: *poll,
            };
            tokio::task::spawn_blocking(move || watch_with_opts(&dir, &out, opts))
                .await
                .map_err(|e| Error::SpriteError(format!("Sprite watch task failed: {e}")))??;
            Ok(())
        }
    }
}

async fn with_spinner<T, F>(message: impl Into<String>, operation: F) -> T
where
    F: Future<Output = T>,
{
    let message = message.into();
    let running = Arc::new(AtomicBool::new(true));
    let spinner_running = Arc::clone(&running);
    let spinner = tokio::spawn(async move {
        let frames = ['|', '/', '-', '\\'];
        let mut frame = 0;
        while spinner_running.load(Ordering::Relaxed) {
            print!("\r{} {}", frames[frame], message);
            let _ = std::io::Write::flush(&mut std::io::stdout());
            frame = (frame + 1) % frames.len();
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    });

    let result = operation.await;
    running.store(false, Ordering::Relaxed);
    let _ = spinner.await;
    print!("\r\x1b[2K");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    result
}

fn resolve_config_from_cli(cli: &Cli, dir: &Path) -> Result<ResolvedConfig> {
    let cli_overrides = CliOverrides {
        bucket: cli.bucket.clone(),
        access_key: cli.access_key.clone(),
        secret_key: cli.secret_key.clone(),
        region: cli.region.clone(),
        endpoint: cli.endpoint.clone(),
        working_dir: Some(dir.to_path_buf()),
    };
    let env = EnvVars::from_env();
    let file_path = find_in_dir(dir).or_else(|| find_in_dir(Path::new(".")));
    let file = match file_path.as_ref() {
        Some(p) => Some(parse_file(p)?),
        None => None,
    };
    Ok(resolve_config(&cli_overrides, file.as_ref(), &env))
}

async fn run_add(paths: &[PathBuf], resolved: &ResolvedConfig) -> Result<()> {
    let client = create_aws_s3_client(&resolved.to_bucket_config()).await?;
    let sizes_ref: Vec<(&str, u32)> = resolved
        .sizes
        .iter()
        .map(|(l, w)| (l.as_str(), *w))
        .collect();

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
                        &sizes_ref,
                        Some(OverridePolicy::Existing),
                    )
                    .await?;
                    println!("Uploaded: {}", path.display());
                }
            }
        } else if path.is_file() {
            upload_image_variants(path, &client, &sizes_ref, Some(OverridePolicy::Existing))
                .await?;
            println!("Uploaded: {}", path.display());
        }
    }
    Ok(())
}

async fn run_list(prefix: Option<&str>, config: &BucketConfig) -> Result<()> {
    let client = create_aws_s3_client(config).await?;
    let pfx = prefix.unwrap_or("");
    let keys = client.list_objects(pfx).await?;

    let mut base_names: Vec<&str> = keys
        .iter()
        .filter(|k| {
            *k != "picture.yml"
                && std::path::Path::new(k)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        })
        .map(|k| k.trim_end_matches(".json"))
        .collect();
    base_names.sort_unstable();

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

fn run_config_check(cli: &Cli, dir: &Path) -> Result<()> {
    let resolved = resolve_config_from_cli(cli, dir)?;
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
    if resolved.secret_key.is_empty() {
        println!("  secret_key:  (not set)");
    } else {
        println!("  secret_key:  ***");
    }
    println!("  region:      {}", resolved.region);
    println!("  endpoint:    {}", resolved.endpoint);
    println!("  working_dir: {}", resolved.working_dir.display());
    let sizes_str = resolved
        .sizes
        .iter()
        .map(|(l, w)| format!("{l}({w})"))
        .collect::<Vec<_>>()
        .join(", ");
    println!("  sizes:       {sizes_str}");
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

fn run_dry_run(cli: &Cli, dir: &Path) -> Result<()> {
    let resolved = resolve_config_from_cli(cli, dir)?;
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
        .map(|(l, w)| format!("{l}({w})"))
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
            "AI: removal={}, describe={}, keywords={:?} (not yet implemented)",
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

        let dimensions = image_bucket_transcoder::image_dimensions(&entry.path).ok();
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
    println!(
        "Total: {} files, {}",
        entries.len(),
        format_size(total_bytes)
    );

    Ok(())
}

async fn run_run(cli: &Cli, dir: &Path) -> Result<()> {
    let resolved = resolve_config_from_cli(cli, dir)?;
    resolved.validate_s3()?;
    let bucket_config = resolved.to_bucket_config();
    println!("Connecting to {}...", resolved.endpoint);
    let client = with_spinner("Connecting to bucket", create_aws_s3_client(&bucket_config)).await?;

    let folder = ImageFolder::new(dir.to_path_buf());
    folder.ensure_dirs()?;

    let entries = folder.scan_with_details()?;

    if entries.is_empty() {
        println!("Nothing to upload");
        return Ok(());
    }

    let sizes = resolved.sizes.clone();

    let total = entries.len();
    let client = Arc::new(client);
    let mut jobs = JoinSet::new();
    let mut next_index = 0;
    let worker_count = 2.min(total);
    let completed = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let batch_spinner_running = Arc::new(AtomicBool::new(true));
    let spinner_running = Arc::clone(&batch_spinner_running);
    let spinner_completed = Arc::clone(&completed);
    let batch_spinner = tokio::spawn(async move {
        let frames = ['|', '/', '-', '\\'];
        let mut frame = 0;
        while spinner_running.load(Ordering::Relaxed) {
            print!(
                "\r{} Uploading batch ({}/{} complete)",
                frames[frame],
                spinner_completed.load(Ordering::Relaxed),
                total
            );
            let _ = std::io::Write::flush(&mut std::io::stdout());
            frame = (frame + 1) % frames.len();
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    });

    type UploadJobResult = (
        crate::ImageEntry,
        String,
        Result<(String, crate::UploadPayload)>,
    );

    fn spawn_upload<C: BucketClient + 'static>(
        jobs: &mut JoinSet<UploadJobResult>,
        entry: crate::ImageEntry,
        client: Arc<C>,
        sizes: Vec<(String, u32)>,
    ) {
        jobs.spawn(async move {
            let file_name = entry
                .path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            println!("Uploading {file_name}...");
            let sizes_ref: Vec<(&str, u32)> = sizes
                .iter()
                .map(|(label, width)| (label.as_str(), *width))
                .collect();
            let result = image_bucket_uploader::upload_image_variants_without_catalog(
                &entry.path,
                client.as_ref(),
                &sizes_ref,
                Some(OverridePolicy::Existing),
            )
            .await;
            (entry, file_name, result)
        });
    }

    for _ in 0..worker_count {
        spawn_upload(
            &mut jobs,
            entries[next_index].clone(),
            Arc::clone(&client),
            sizes.clone(),
        );
        next_index += 1;
    }

    let mut uploaded = 0u32;
    let mut failed = 0u32;
    let mut catalog_updates: Vec<(String, String)> = Vec::new();
    while let Some(result) = jobs.join_next().await {
        let (entry, file_name, result) =
            result.map_err(|e| Error::Other(format!("upload worker failed: {e}")))?;
        if next_index < total {
            spawn_upload(
                &mut jobs,
                entries[next_index].clone(),
                Arc::clone(&client),
                sizes.clone(),
            );
            next_index += 1;
        }

        match result {
            Ok((base_name, payload)) => {
                catalog_updates.push((base_name, payload.original_hash));
                folder.move_to_processed(&entry.path)?;
                println!("  ✓ {file_name} → processed/");
                uploaded += 1;
            }
            Err(e) => {
                folder.move_to_failed(&entry.path, &e.to_string())?;
                println!("  ✗ {file_name} → failed/: {e}");
                failed += 1;
            }
        }
        completed.fetch_add(1, Ordering::Relaxed);
    }

    if !catalog_updates.is_empty() {
        image_bucket_uploader::update_picture_yaml_batch(client.as_ref(), &catalog_updates).await?;
    }

    batch_spinner_running.store(false, Ordering::Relaxed);
    let _ = batch_spinner.await;
    print!("\r\x1b[2K");
    let _ = std::io::Write::flush(&mut std::io::stdout());

    println!();
    println!("Uploaded {uploaded}, failed {failed}");

    Ok(())
}

async fn run_watch(cli: &Cli, dir: &Path) -> Result<()> {
    let resolved = resolve_config_from_cli(cli, dir)?;
    resolved.validate_s3()?;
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
                    println!("  ✓ {file_name} → processed/");
                }
                Err(e) => {
                    folder.move_to_failed(&entry.path, &e.to_string())?;
                    println!("  ✗ {file_name} → failed/: {e}");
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
                        println!("  ✓ {file_name} → processed/");
                    }
                    Err(e) => {
                        let _ = folder.move_to_failed(path, &e.to_string());
                        println!("  ✗ {file_name} → failed/: {e}");
                    }
                }
            }
        }
    })
    .await
    .map_err(|e| Error::Other(format!("Watcher task failed: {e}")))?;

    Ok(())
}

async fn run_extract(
    paths: &[PathBuf],
    size: &str,
    format: &str,
    output: &Path,
    config: &BucketConfig,
) -> Result<()> {
    let client = create_aws_s3_client(config).await?;
    let scan_paths = if paths.is_empty() {
        vec![std::env::current_dir().map_err(|e| Error::Other(e.to_string()))?]
    } else {
        paths.to_vec()
    };

    let summary = extract::download_wiki_images(&client, &scan_paths, size, format, output).await?;

    println!("Scanned {} files", summary.files_scanned);
    println!("Found {} wiki links", summary.links_found);
    println!("Downloaded {} images", summary.downloaded);
    println!("Skipped (cached) {}", summary.skipped_cached);
    println!("Skipped (not found) {}", summary.skipped_missing);

    if !summary.errors.is_empty() {
        for err in &summary.errors {
            eprintln!("  Error: {err}");
        }
    }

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
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    let (unit, label) = if bytes >= MB { (MB, "MB") } else { (KB, "KB") };
    let whole = bytes / unit;
    let tenths = ((bytes % unit) * 10 + unit / 2) / unit;
    if tenths >= 10 {
        format!("{}.0 {label}", whole + 1)
    } else {
        format!("{whole}.{tenths} {label}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DEFAULT_DIR, FAILED_DIR, PROCESSED_DIR};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};

    // ── Mock S3 client ──────────────────────────────────────────────────

    struct MockBucketClient {
        bucket: String,
        objects: Arc<Mutex<HashMap<String, Vec<u8>>>>,
        upload_calls: Arc<AtomicU32>,
        fail_after: u32,
    }

    impl MockBucketClient {
        fn new(bucket: &str, fail_after: u32) -> Self {
            Self {
                bucket: bucket.to_string(),
                objects: Arc::new(Mutex::new(HashMap::new())),
                upload_calls: Arc::new(AtomicU32::new(0)),
                fail_after,
            }
        }
    }

    impl BucketClient for MockBucketClient {
        async fn upload(&self, key: &str, data: Vec<u8>) -> Result<()> {
            let calls = self.upload_calls.fetch_add(1, Ordering::SeqCst) + 1;
            if calls > self.fail_after {
                return Err(Error::Other("mock upload failure".into()));
            }
            self.objects
                .lock()
                .expect("mock object lock poisoned")
                .insert(key.to_string(), data);
            Ok(())
        }

        async fn object_exists(&self, key: &str) -> Result<bool> {
            Ok(self
                .objects
                .lock()
                .expect("mock object lock poisoned")
                .contains_key(key))
        }

        async fn get_object(&self, key: &str) -> Result<Option<Vec<u8>>> {
            Ok(self
                .objects
                .lock()
                .expect("mock object lock poisoned")
                .get(key)
                .cloned())
        }

        async fn delete_object(&self, key: &str) -> Result<()> {
            self.objects
                .lock()
                .expect("mock object lock poisoned")
                .remove(key);
            Ok(())
        }

        async fn list_objects(&self, _prefix: &str) -> Result<Vec<String>> {
            Ok(self
                .objects
                .lock()
                .expect("mock object lock poisoned")
                .keys()
                .cloned()
                .collect())
        }

        fn bucket(&self) -> &str {
            &self.bucket
        }
    }

    // ── Helpers ─────────────────────────────────────────────────────────

    fn create_test_image(path: &std::path::Path) {
        let img = image::RgbaImage::new(2, 2);
        img.save(path).expect("failed to save test image");
    }

    fn setup_folder() -> (tempfile::TempDir, PathBuf, ImageFolder) {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let root = dir.path().join(DEFAULT_DIR);
        let folder = ImageFolder::new(root.clone());
        folder.ensure_dirs().expect("failed to ensure dirs");
        (dir, root, folder)
    }

    // ── Existing tests ──────────────────────────────────────────────────

    #[test]
    fn test_format_size_kb() {
        assert_eq!(format_size(500), "0.5 KB");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(2048), "2.0 KB");
    }

    #[test]
    fn test_format_size_mb() {
        assert_eq!(format_size(1_048_576), "1.0 MB");
        assert_eq!(format_size(2_097_152), "2.0 MB");
    }

    #[test]
    fn test_applicable_sizes_none() {
        let sizes = vec![("large".to_string(), 1024)];
        let result = applicable_sizes(800, &sizes);
        assert_eq!(result, vec!["original"]);
    }

    #[test]
    fn test_applicable_sizes_some() {
        let sizes = vec![("large".to_string(), 1024), ("medium".to_string(), 512)];
        let result = applicable_sizes(2000, &sizes);
        assert_eq!(result, vec!["original", "large", "medium"]);
    }

    #[test]
    fn test_applicable_sizes_exact() {
        let sizes = vec![("large".to_string(), 1024)];
        let result = applicable_sizes(1024, &sizes);
        assert_eq!(result, vec!["original"]);
    }

    // ── Step 4: `run` command tests ─────────────────────────────────────

    #[tokio::test]
    async fn test_run_empty_dir() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let root = dir.path().join(DEFAULT_DIR);
        let folder = ImageFolder::new(root.clone());
        folder.ensure_dirs().expect("failed to ensure dirs");

        let client = MockBucketClient::new("test-bucket", u32::MAX);
        let sizes: Vec<(String, u32)> =
            vec![("large".to_string(), 1024), ("medium".to_string(), 512)];

        let (uploaded, failed) = crate::run_batch(&root, &client, &sizes)
            .await
            .expect("batch upload should succeed");
        assert_eq!(uploaded, 0);
        assert_eq!(failed, 0);
    }

    #[tokio::test]
    async fn test_run_single_file_uploaded_to_processed() {
        let (_dir, root, _folder) = setup_folder();
        create_test_image(&root.join("test.png"));

        let client = MockBucketClient::new("test-bucket", u32::MAX);
        let sizes: Vec<(String, u32)> = vec![("large".to_string(), 1024)];

        let (uploaded, failed) = crate::run_batch(&root, &client, &sizes)
            .await
            .expect("batch upload should succeed");
        assert_eq!(uploaded, 1);
        assert_eq!(failed, 0);

        // File moved to processed/
        let processed_dir = root.join(PROCESSED_DIR);
        let entries: Vec<_> = std::fs::read_dir(&processed_dir)
            .expect("failed to read dir")
            .filter_map(std::result::Result::ok)
            .collect();
        assert_eq!(entries.len(), 1);
        let p = entries[0].path();
        let name = p
            .file_name()
            .expect("file name should exist")
            .to_string_lossy();
        assert!(name.starts_with("test_"));
    }

    #[tokio::test]
    async fn test_run_mixed_success_failure() {
        let (_dir, root, _folder) = setup_folder();
        create_test_image(&root.join("ok.png"));
        create_test_image(&root.join("bad.png"));

        // Each file does 4 upload calls (avif, webp, json, yml).
        // fail_after = 4 means the first file's 4 uploads succeed,
        // and the second file's first upload fails.
        let client = MockBucketClient::new("test-bucket", 4);
        let sizes: Vec<(String, u32)> = vec![("large".to_string(), 1024)];

        let (uploaded, failed) = crate::run_batch(&root, &client, &sizes)
            .await
            .expect("batch upload should succeed");
        assert_eq!(uploaded, 1);
        assert_eq!(failed, 1);

        // One file in processed/, one in failed/ (plus .error sidecar)
        let processed_entries: Vec<_> = std::fs::read_dir(root.join(PROCESSED_DIR))
            .expect("failed to read dir")
            .filter_map(std::result::Result::ok)
            .collect();
        let failed_entries: Vec<_> = std::fs::read_dir(root.join(FAILED_DIR))
            .expect("failed to read dir")
            .filter_map(std::result::Result::ok)
            .collect();
        assert!(
            !processed_entries.is_empty(),
            "expected files in processed/"
        );
        assert!(!failed_entries.is_empty(), "expected files in failed/");
    }

    #[tokio::test]
    async fn test_run_dispatch_empty_dir() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let cli = Cli {
            bucket: Some("test-bucket".into()),
            access_key: Some("test-key".into()),
            secret_key: Some("test-secret".into()),
            region: Some("us-east-1".into()),
            endpoint: Some("http://localhost:0".into()),
            command: Commands::Run {
                dir: dir.path().to_path_buf(),
            },
        };
        let result = dispatch(&cli).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_dry_run_empty_dir() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let cli = Cli {
            bucket: None,
            access_key: None,
            secret_key: None,
            region: None,
            endpoint: None,
            command: Commands::DryRun {
                dir: dir.path().to_path_buf(),
            },
        };
        let result = dispatch(&cli).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_dry_run_nonexistent_dir() {
        let dir = std::path::PathBuf::from("/nonexistent_test_dir_im");
        let cli = Cli {
            bucket: None,
            access_key: None,
            secret_key: None,
            region: None,
            endpoint: None,
            command: Commands::DryRun { dir: dir.clone() },
        };
        let result = dispatch(&cli).await;
        assert!(result.is_err());
    }
}

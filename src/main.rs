use std::path::PathBuf;

use clap::{Parser, Subcommand};

use image_uploader::{
    create_aws_s3_client, delete_image, find_in_dir, parse_file, process_directory,
    resolve_config, upload_image_variants, BucketClient, BucketConfig, CliOverrides, EnvVars,
    OverridePolicy,
};

#[derive(Parser)]
#[command(name = "im", about = "Upload and manage images in S3-compatible buckets")]
struct Cli {
    #[arg(long = "bucket", env = "IMAGE_BUCKET")]
    bucket: Option<String>,

    #[arg(long = "access-key", env = "AWS_ACCESS_KEY_ID")]
    access_key: Option<String>,

    #[arg(long = "secret-key", env = "AWS_SECRET_ACCESS_KEY")]
    secret_key: Option<String>,

    #[arg(long = "region", env = "AWS_REGION")]
    region: Option<String>,

    #[arg(long = "endpoint", env = "S3_ENDPOINT")]
    endpoint: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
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
    /// Validate and print resolved config from .im.toml + env + CLI flags
    ConfigCheck {
        /// Working directory to scan for .im.toml (default: .images)
        #[arg(long, default_value = ".images")]
        dir: PathBuf,
    },
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    let result = match &cli.command {
        Commands::Add { paths } => {
            let config = build_bucket_config(&cli);
            run_add(paths, &config).await
        }
        Commands::List { prefix } => {
            let config = build_bucket_config(&cli);
            run_list(prefix, &config).await
        }
        Commands::Delete { base_name } => {
            let config = build_bucket_config(&cli);
            run_delete(base_name, &config).await
        }
        Commands::ConfigCheck { dir } => run_config_check(&cli, dir).await,
    };

    if let Err(e) = result {
        eprintln!("Error: {e}");
        std::process::exit(1);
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

async fn run_add(paths: &[PathBuf], config: &BucketConfig) -> Result<(), Box<dyn std::error::Error>> {
    let client = create_aws_s3_client(config).await?;

    for path in paths {
        if path.is_dir() {
            process_directory(path, config).await?;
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

async fn run_list(
    prefix: &Option<String>,
    config: &BucketConfig,
) -> Result<(), Box<dyn std::error::Error>> {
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

async fn run_delete(
    base_name: &str,
    config: &BucketConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let client = create_aws_s3_client(config).await?;
    delete_image(&client, base_name).await?;
    println!("Deleted: {base_name}");
    Ok(())
}

async fn run_config_check(
    cli: &Cli,
    dir: &PathBuf,
) -> Result<(), Box<dyn std::error::Error>> {
    let cli_overrides = CliOverrides {
        bucket: cli.bucket.clone(),
        access_key: cli.access_key.clone(),
        secret_key: cli.secret_key.clone(),
        region: cli.region.clone(),
        endpoint: cli.endpoint.clone(),
        working_dir: Some(dir.clone()),
    };
    let env = EnvVars::from_env();
    let file_path = find_in_dir(dir);
    let file = file_path.as_ref().and_then(|p| parse_file(p).ok());
    let resolved = resolve_config(cli_overrides, file, &env);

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

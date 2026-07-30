use std::path::PathBuf;

use clap::{Parser, Subcommand};

use image_uploader::{
    create_aws_s3_client, delete_image, process_directory, upload_image_variants, BucketClient,
    BucketConfig, OverridePolicy,
};

#[derive(Parser)]
#[command(name = "im", about = "Upload and manage images in S3-compatible buckets")]
struct Cli {
    #[arg(long = "bucket", env = "IMAGE_BUCKET")]
    bucket: String,

    #[arg(long = "access-key", env = "AWS_ACCESS_KEY_ID")]
    access_key: String,

    #[arg(long = "secret-key", env = "AWS_SECRET_ACCESS_KEY")]
    secret_key: String,

    #[arg(long = "region", env = "AWS_REGION", default_value = "us-east-1")]
    region: String,

    #[arg(long = "endpoint", env = "S3_ENDPOINT", default_value = "aws")]
    endpoint: String,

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
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    let config = BucketConfig::builder()
        .bucket(&cli.bucket)
        .access_key(&cli.access_key)
        .secret_key(&cli.secret_key)
        .region(&cli.region)
        .endpoint_url(&cli.endpoint)
        .build();

    let result = match &cli.command {
        Commands::Add { paths } => run_add(paths, &config).await,
        Commands::List { prefix } => run_list(prefix, &config).await,
        Commands::Delete { base_name } => run_delete(base_name, &config).await,
    };

    if let Err(e) = result {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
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

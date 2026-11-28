#![allow(clippy::multiple_crate_versions)]

mod protocol;
mod transport;

use std::path::{Path, PathBuf};

use clap::Parser;
use image_bucket_core::{
    CliOverrides, EnvVars, ResolvedConfig, find_in_dir, parse_file, resolve_config,
};
use image_bucket_uploader::create_aws_s3_client;

use crate::protocol::ServerState;
use crate::transport::{run_http_transport, run_stdio_transport};

#[derive(Parser)]
#[command(
    name = "image-bucket-mcp",
    version,
    about = "MCP server for image bucket access"
)]
struct Cli {
    /// Working directory for .im.toml config
    #[arg(short, long, default_value = ".")]
    dir: PathBuf,

    /// Transport: stdio, http, or both
    #[arg(short, long, default_value = "stdio")]
    transport: String,

    /// HTTP port (only used with http or both transports)
    #[arg(short, long, default_value_t = 3100)]
    port: u16,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    let resolved = match resolve_config_from_dir(&cli.dir) {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = resolved.validate_s3() {
        eprintln!("{e}");
        std::process::exit(1);
    }
    let bucket_config = resolved.to_bucket_config();
    let client = match create_aws_s3_client(&bucket_config).await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Failed to create S3 client: {e}");
            std::process::exit(1);
        }
    };

    let state = ServerState::new(client);

    let result = match cli.transport.as_str() {
        "stdio" => run_stdio_transport(state).await,
        "http" => run_http_transport(state, cli.port).await,
        "both" => {
            let state2 = state.clone();
            let http = tokio::spawn(run_http_transport(state2, cli.port));
            let stdio_result = run_stdio_transport(state).await;
            let _ = http.await;
            stdio_result
        }
        other => {
            eprintln!("Unknown transport: {other}. Use stdio, http, or both.");
            std::process::exit(1);
        }
    };
    if let Err(err) = result {
        report_transport_error("transport error", err.as_ref());
    }
}

fn report_transport_error(context: &str, err: &(dyn std::error::Error + Send + Sync)) {
    eprintln!("{context}: {err}");
    std::process::exit(1);
}

fn resolve_config_from_dir(dir: &Path) -> image_bucket_core::Result<ResolvedConfig> {
    let cli_overrides = CliOverrides {
        bucket: None,
        access_key: None,
        secret_key: None,
        region: None,
        endpoint: None,
        working_dir: Some(dir.to_path_buf()),
    };
    let env = EnvVars::from_env();
    let file_path = find_in_dir(dir);
    let file = match file_path.as_ref() {
        Some(p) => Some(parse_file(p)?),
        None => None,
    };
    Ok(resolve_config(&cli_overrides, file.as_ref(), &env))
}

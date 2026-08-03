#![allow(clippy::multiple_crate_versions)]

use clap::Parser;
use image_uploader::cli::{Cli, dispatch};

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if let Err(e) = dispatch(&cli).await {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}

use std::path::PathBuf;

use dialoguer::{Confirm, Input, Select};

use crate::config_file::{AiConfig, FileConfig, SizeEntry};
use crate::errors::{Error, Result};

pub fn run_init() -> Result<()> {
    let path = PathBuf::from(".im.toml");

    if path.exists() {
        let proceed = Confirm::new()
            .with_prompt(".im.toml already exists. Overwrite?")
            .default(false)
            .interact()
            .map_err(|e| Error::Other(e.to_string()))?;
        if !proceed {
            println!("Init cancelled.");
            return Ok(());
        }
    }

    println!("── im init ──────────────────────────────────────");
    println!("Let's set up your .im.toml configuration file.\n");

    // ── Bucket ───────────────────────────────────────────────
    let bucket: String = Input::new()
        .with_prompt("Bucket name")
        .interact_text()
        .map_err(|e| Error::Other(e.to_string()))?;

    // ── Region ───────────────────────────────────────────────
    let region: String = Input::new()
        .with_prompt("Region")
        .default("us-east-1".into())
        .interact_text()
        .map_err(|e| Error::Other(e.to_string()))?;

    // ── Endpoint ─────────────────────────────────────────────
    let endpoint_options = &[
        "aws (Amazon Web Services)",
        "Cloudflare R2",
        "Backblaze B2",
        "MinIO",
        "Custom URL",
    ];
    let endpoint_selection = Select::new()
        .with_prompt("S3-compatible endpoint")
        .items(endpoint_options)
        .default(0)
        .interact()
        .map_err(|e| Error::Other(e.to_string()))?;

    let endpoint: Option<String> = match endpoint_selection {
        0 => None,
        1 => {
            let account: String = Input::new()
                .with_prompt("Cloudflare account ID")
                .interact_text()
                .map_err(|e| Error::Other(e.to_string()))?;
            Some(format!("https://{}.r2.cloudflarestorage.com", account))
        }
        2 => Some(
            Input::new()
                .with_prompt(
                    "Backblaze B2 endpoint\n  (e.g. https://s3.us-west-004.backblazeb2.com)",
                )
                .interact_text()
                .map_err(|e| Error::Other(e.to_string()))?,
        ),
        3 => Some(
            Input::new()
                .with_prompt("MinIO endpoint\n  (e.g. http://localhost:9000)")
                .interact_text()
                .map_err(|e| Error::Other(e.to_string()))?,
        ),
        4 => Some(
            Input::new()
                .with_prompt("Custom endpoint URL")
                .interact_text()
                .map_err(|e| Error::Other(e.to_string()))?,
        ),
        _ => unreachable!(),
    };

    // ── Sizes ────────────────────────────────────────────────
    let size_options = &[
        "Large (1024) + Medium (512)",
        "Large (1920) + Medium (1024) + Thumb (320)",
        "Custom sizes",
    ];
    let size_selection = Select::new()
        .with_prompt("Image sizes to generate")
        .items(size_options)
        .default(0)
        .interact()
        .map_err(|e| Error::Other(e.to_string()))?;

    let sizes: Vec<SizeEntry> = match size_selection {
        0 => vec![
            SizeEntry {
                label: "large".into(),
                width: 1024,
            },
            SizeEntry {
                label: "medium".into(),
                width: 512,
            },
        ],
        1 => vec![
            SizeEntry {
                label: "large".into(),
                width: 1920,
            },
            SizeEntry {
                label: "medium".into(),
                width: 1024,
            },
            SizeEntry {
                label: "thumb".into(),
                width: 320,
            },
        ],
        2 => {
            let mut custom = Vec::new();
            loop {
                let label: String = Input::new()
                    .with_prompt("Size label (e.g. large)")
                    .interact_text()
                    .map_err(|e| Error::Other(e.to_string()))?;
                let width: u32 = loop {
                    let input: String = Input::new()
                        .with_prompt("Width in pixels")
                        .interact_text()
                        .map_err(|e| Error::Other(e.to_string()))?;
                    match input.parse() {
                        Ok(w) if w > 0 => break w,
                        _ => eprintln!("  Enter a positive number."),
                    }
                };
                custom.push(SizeEntry { label, width });

                let more = Confirm::new()
                    .with_prompt("Add another size?")
                    .default(false)
                    .interact()
                    .map_err(|e| Error::Other(e.to_string()))?;
                if !more {
                    break;
                }
            }
            custom
        }
        _ => unreachable!(),
    };

    // ── AI configuration ─────────────────────────────────────
    let configure_ai = Confirm::new()
        .with_prompt("Configure AI description/removal?")
        .default(false)
        .interact()
        .map_err(|e| Error::Other(e.to_string()))?;

    let ai: Option<AiConfig> = if configure_ai {
        let ai_options = &["OpenAI", "Gemini"];
        let ai_selection = Select::new()
            .with_prompt("AI provider")
            .items(ai_options)
            .default(0)
            .interact()
            .map_err(|e| Error::Other(e.to_string()))?;
        let provider = Some(ai_options[ai_selection].to_lowercase());

        let api_key: String = Input::new()
            .with_prompt("API key")
            .interact_text()
            .map_err(|e| Error::Other(e.to_string()))?;

        let remove_sensitive = Confirm::new()
            .with_prompt("Remove sensitive keywords?")
            .default(false)
            .interact()
            .map_err(|e| Error::Other(e.to_string()))?;

        let describe = Confirm::new()
            .with_prompt("Generate image descriptions?")
            .default(false)
            .interact()
            .map_err(|e| Error::Other(e.to_string()))?;

        let keywords: Option<Vec<String>> = if remove_sensitive {
            let kw: String = Input::new()
                .with_prompt("Sensitive keywords (comma-separated)")
                .interact_text()
                .map_err(|e| Error::Other(e.to_string()))?;
            Some(
                kw.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
            )
        } else {
            None
        };

        Some(AiConfig {
            provider,
            api_key: Some(api_key),
            remove_sensitive: Some(remove_sensitive),
            keywords,
            describe: Some(describe),
        })
    } else {
        None
    };

    // ── Write TOML ───────────────────────────────────────────
    let config = FileConfig {
        bucket: Some(bucket),
        region: Some(region),
        endpoint,
        sizes: Some(sizes),
        ai,
    };

    let toml_str = toml::to_string_pretty(&config)
        .map_err(|e| Error::Other(format!("Failed to serialize config: {e}")))?;

    std::fs::write(&path, toml_str)?;
    println!("\n✓ Created .im.toml");

    Ok(())
}

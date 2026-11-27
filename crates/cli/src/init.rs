use std::path::PathBuf;

use dialoguer::{Confirm, Input, Select};

use crate::config_file::{AiConfig, FileConfig, SizeEntry};
use crate::errors::{Error, Result};

/// Interactively create a `.im.toml` configuration file.
///
/// # Errors
///
/// Returns an error if a prompt fails, the config cannot be serialized, or the
/// file cannot be written.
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

    let bucket = prompt_string("Bucket name", None)?;
    let region = prompt_string("Region", Some("us-east-1"))?;
    let endpoint = prompt_endpoint()?;
    let sizes = prompt_sizes()?;
    let ai = prompt_ai()?;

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

/// Prompt for a free-form string, optionally with a default value.
fn prompt_string(prompt: &str, default: Option<&str>) -> Result<String> {
    let mut input = Input::<String>::new().with_prompt(prompt);
    if let Some(d) = default {
        input = input.default(d.into());
    }
    input
        .interact_text()
        .map_err(|e| Error::Other(e.to_string()))
}

/// Prompt for the S3-compatible endpoint selection.
fn prompt_endpoint() -> Result<Option<String>> {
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

    match endpoint_selection {
        0 => Ok(None),
        1 => {
            let account = prompt_string("Cloudflare account ID", None)?;
            Ok(Some(format!("https://{account}.r2.cloudflarestorage.com")))
        }
        2 => Ok(Some(prompt_string(
            "Backblaze B2 endpoint\n  (e.g. https://s3.us-west-004.backblazeb2.com)",
            None,
        )?)),
        3 => Ok(Some(prompt_string(
            "MinIO endpoint\n  (e.g. http://localhost:9000)",
            None,
        )?)),
        4 => Ok(Some(prompt_string("Custom endpoint URL", None)?)),
        _ => unreachable!(),
    }
}

/// Prompt for which image sizes to generate.
fn prompt_sizes() -> Result<Vec<SizeEntry>> {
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

    match size_selection {
        0 => Ok(vec![
            SizeEntry {
                label: "large".into(),
                width: 1024,
            },
            SizeEntry {
                label: "medium".into(),
                width: 512,
            },
        ]),
        1 => Ok(vec![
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
        ]),
        2 => {
            let mut custom = Vec::new();
            loop {
                let label = prompt_string("Size label (e.g. large)", None)?;
                let width: u32 = loop {
                    let input = prompt_string("Width in pixels", None)?;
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
            Ok(custom)
        }
        _ => unreachable!(),
    }
}

/// Prompt for AI description/removal configuration.
fn prompt_ai() -> Result<Option<AiConfig>> {
    let configure_ai = Confirm::new()
        .with_prompt("Configure AI description/removal? (note: not yet implemented in uploads)")
        .default(false)
        .interact()
        .map_err(|e| Error::Other(e.to_string()))?;

    if !configure_ai {
        return Ok(None);
    }

    let ai_options = &["OpenAI", "Gemini"];
    let ai_selection = Select::new()
        .with_prompt("AI provider")
        .items(ai_options)
        .default(0)
        .interact()
        .map_err(|e| Error::Other(e.to_string()))?;
    let provider = Some(ai_options[ai_selection].to_lowercase());

    let api_key = prompt_string("API key", None)?;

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
        let kw = prompt_string("Sensitive keywords (comma-separated)", None)?;
        Some(
            kw.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
        )
    } else {
        None
    };

    Ok(Some(AiConfig {
        provider,
        api_key: Some(api_key),
        remove_sensitive: Some(remove_sensitive),
        keywords,
        describe: Some(describe),
    }))
}

# AGENTS.md — image-bucket-manager

## Project structure

Single Rust crate (`image_uploader`), `edition = "2024"` — requires Rust 1.85+ (nightly or very recent stable). No workspace, no CI, no rustfmt/clippy config.

## Entrypoints

- **Public API**: `process_directory(path, config)` in `src/lib.rs` — convenience function that iterates a local directory, hardcoding sizes `[("large", 1024), ("medium", 512)]` and `OverridePolicy::Existing`.
- **Core function**: `uploader::upload_image_variants` — takes file bytes, S3 client, size list `&[(&str, u32)]`, optional override policy.

## S3 client config (typestate builder)

`BucketConfig::builder()` requires `.bucket()`, `.access_key()`, `.secret_key()` (any order), then `.build()`. Region defaults to `"us-east-1"`. Endpoint defaults to `"aws"` (real AWS); set to a custom URL for S3-compatible alternatives. If you add new config fields, extend the builder typestate in `config.rs`.

## Tests

- `cargo test` — runs all tests (both `#[test]` and `#[tokio::test]`). No external services required.
- Dev-deps `s3s`, `s3s-aws`, `s3s-fs` are present but not yet used in tests.

## Image processing

- Resize with Lanczos3 filter (`image::imageops::FilterType::Lanczos3`).
- Outputs AVIF and WebP for every size.
- Always includes an `"original"` size variant at full resolution.
- Skips a size if `target_width >= original_width`.

## Hashing

BLAKE3 → first 6 bytes → Crockford base32 → 10-character string. See `src/hash_utils.rs`.

## Metadata

- Per-image JSON uploaded as `{base_name}.json`.
- Central YAML catalog at `picture.yml` (list of `{base_name, hash}` records).

## OverridePolicy

- `OverridePolicy::None` (default) — errors if `{base_name}.json` already exists.
- `OverridePolicy::Existing` — deletes all existing variants + JSON before uploading.

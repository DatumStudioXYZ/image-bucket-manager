# Changelog

## Phase 1 — Core Library: Image Processing & S3 Upload

**Why:** The project started as a Rust library for uploading image variants (AVIF, WebP) to S3-compatible storage with deduplication and metadata tracking.

**How:**

- **Initial scaffold** (`38069ae`): Cargo project with core modules for image processing (`image_processor.rs`), S3 client abstraction (`bucket_client.rs`), hashing via BLAKE3+Crockford base32 (`hash_utils.rs`), and metadata serialization (`metadata.rs`).

- **Error handling & polish** (`4ea3f31`, `0aa6e3d`): Defined a custom `Error` enum with `From` impls for IO, image, serialization, and S3 errors. Created a typestate `BucketConfig` builder that enforces bucket/access_key/secret_key at compile time. Added `.gitignore`, cleaned clippy warnings.

- **Upload pipeline** (`uploader.rs`, `metadata.rs`): `upload_image_variants` is the core function — reads a file, decodes the image, hashes it, resizes to requested sizes with Lanczos3, encodes to AVIF and WebP, uploads each variant, writes per-image JSON metadata, and appends to a central `picture.yml` YAML catalog. The `OverridePolicy` enum controls whether existing files are overwritten or protected.

---

## Phase 2 — CLI Binary: add/list/delete Commands

**Why:** The library needed a user-facing CLI so operators could upload, list, and delete images from a bucket without writing Rust code.

**How:**

- **CLI binary** (`0ff9697`): Clap-based CLI (`src/main.rs`) with `Add`, `List`, and `Delete` subcommands. The `Add` command iterates files/directories and calls `upload_image_variants` with hardcoded sizes `[("large", 1024), ("medium", 512)]` and `OverridePolicy::Existing`.

- **Integration tests** (`tests/integration.rs`): End-to-end tests using the AWS SDK with real credentials against a configurable endpoint — verified basic upload, override behavior, size skipping, and hash consistency. Dev-dependencies `s3s*` (S3 mock) were added but not yet wired.

- **AGENTS.md**: A project guide was created documenting conventions for AI coding assistants — build system, entrypoints, test commands, image processing rules, and configuration patterns.

---

## Phase 3 — Config File & Multi-Source Resolution

**Why:** Hardcoded sizes and credentials in CLI flags were inflexible. Users needed a config file (`.im.toml`) that could be checked into repos, with CLI flags and environment variables overriding it for CI/CD.

**How:**

- **`.im.toml` parsing** (`src/config_file.rs`, `ee978cb`): Serde-deserializable `FileConfig` struct mirroring the TOML schema — supports bucket, region, endpoint, custom sizes, and an optional `[ai]` block for future AI image analysis (provider, API key, keyword redaction, description generation). `find_in_dir` scans the working directory (not parents) for `.im.toml`.

- **Three-tier merge** (`src/config.rs`): Introduced `ResolvedConfig` that merges CLI overrides > `.im.toml` > environment variables with explicit priority. `CliOverrides` captures CLI flags. `EnvVars` reads `IMAGE_BUCKET`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_REGION`, and `S3_ENDPOINT`. The `resolve_config()` function combines all three into a single `ResolvedConfig`, which can produce a `BucketConfig` via `to_bucket_config()`.

- **Config-check command**: `im config-check --dir .images` validates and prints the resolved config, useful for debugging merge issues.

- **`ConfigError` variant** added to the `Error` enum for TOML parse failures.

---

## Phase 4 — Folder Lifecycle: Scan, Process, Archive

**Why:** Previously the CLI just uploaded files in-place. For a production watcher/runner, we needed a working directory convention: drop images in, they get processed, and moved to `processed/` or `failed/` subdirectories.

**How:**

- **`ImageFolder`** (`src/folder.rs`, `709f7cb`): Manages a root directory (default `.images`) with `processed/` and `failed/` subdirectories. `ensure_dirs()` creates the structure if missing. `scan()` lists image files at the root level (non-recursive, skips hidden files and subdirectories). `scan_with_details()` also returns file size and extension. `move_to_processed()` and `move_to_failed()` rename files (not copy) with a `{stem}_{YYYYMMDD_HHMMSS}{ext}` timestamp suffix to prevent collisions. `move_to_failed` also writes a `.error` sidecar file.

- **7 unit tests** covering directory creation/idempotency, scan filtering, empty folders, file moves with timestamps, and image extension detection.

---

## Phase 5 — Commands: dry-run, run, watch

**Why:** Operators needed a dry-run to preview what would upload, a run command for batch processing, and a watch command for continuous monitoring.

**How:**

- **CLI module extraction** (`src/cli.rs`, `a8930b7`): Moved `Cli`, `Commands`, and dispatch logic from `main.rs` into a dedicated module. Added backward-compat `Remove` alias for `Delete`. The `Cli` struct gained global `--bucket`, `--access-key`, `--secret-key`, `--region`, `--endpoint` flags with environment variable fallback.

- **`dry-run`**: Scans the folder, resolves config (respecting `.im.toml`), and prints a formatted table of files with dimensions, applicable sizes (calculating which variants would be generated), and a total size summary. AI config is noted if present. Does not create directories or upload anything.

- **`run`**: Full batch pipeline — resolves config, creates S3 client via `ResolvedConfig::to_bucket_config()`, ensures directories, scans, and uploads each image using sizes from resolved config (not hardcoded). On success moves to `processed/`, on error moves to `failed/` and continues. Prints per-file progress with check/cross marks and a final tally. `process_directory` was deprecated in favor of `run_batch`.

- **`watch`**: Same pipeline as `run` but stays running with `notify`/`notify-debouncer-mini`. Performs an initial scan of existing files, then watches the directory for new files (debounced 2 seconds). New images are uploaded and moved automatically.

---

## Phase 6 — Tests for run & dry-run

**Why:** The run command's batch logic (`scan → upload → move_to_processed/failed`) was untested. We needed confidence that file lifecycle works correctly without hitting real S3.

**How:**

- **`MockBucketClient`** (`cd6ccd6`): Implements the `BucketClient` trait with in-memory `HashMap` storage and a configurable `fail_after` counter to simulate partial failures. Uses `Arc<AtomicU32>` to track upload call order across the batch.

- **4 new tests**:
  - `test_run_empty_dir`: `run_batch` on an empty folder returns `(0, 0)` without errors.
  - `test_run_single_file_uploaded_to_processed`: A valid 2×2 PNG is uploaded (avif, webp, json, yml) and the source file is moved to `processed/` with a timestamp.
  - `test_run_mixed_success_failure`: Two files with `fail_after=4` — first file's 4 uploads succeed (→ `processed/`), second file's first upload fails (→ `failed/` with `.error` sidecar).
  - `test_run_dispatch_empty_dir`: End-to-end test through `dispatch()` with dummy credentials, verifying the "Nothing to upload" early return.
   - `test_dry_run_nonexistent_dir`: Verifies `dry-run --dir /nonexistent` returns an error from `scan_with_details`.

---

## Phase 7 — Init Command: Interactive Config Generation

**Why:** Setting up a `.im.toml` file by hand requires knowing the schema. A guided wizard reduces friction and prevents config errors.

**How:**

- **`im init` command** (`src/init.rs`): Interactive CLI wizard that creates `.im.toml` by asking questions with multiple-choice selection. Checks for existing `.im.toml` before overwriting.

- **Questions asked:**
  - Bucket name (text input)
  - Region (defaults to `us-east-1`)
  - S3-compatible endpoint — multiple choice: AWS, Cloudflare R2 (prompts for account ID), Backblaze B2, MinIO, or Custom URL
  - Image sizes — presets: Large+Medium (1024/512), Large+Medium+Thumb (1920/1024/320), or custom (loop to add label/width pairs)
  - AI config — opt-in with provider (OpenAI/Gemini), API key, keyword redaction, and description generation

- **`dialoguer` dependency**: Added for interactive prompts (Select, Input, Confirm).

- **Config serialization** (`src/config_file.rs`): Added `Serialize` derives with `skip_serializing_if` to `FileConfig`, `SizeEntry`, and `AiConfig` so `toml::to_string_pretty` produces a clean TOML output without `null` values.

---

## Phase 8 — Workspace Restructure, Wiki Links, MCP Server & Frontend SDKs

**Why:** The project needed to grow from a single Rust CLI into an ecosystem — with an MCP server for AI agents to access the bucket, frontend SDKs for web apps in React/Svelte/Solid/Leptos, and a wiki-link extractor for markdown workflows.

**How:**

- **Cargo workspace restructure**: Converted root into a virtual workspace with `crates/cli/`, `crates/mcp-server/`, and `crates/leptos/` as members. Existing code moved to `crates/cli/` without changes.

- **`im extract` command** (`crates/cli/src/extract.rs`): Scans text files for `[[base_name]]`, `[[base_name|size]]`, and `[[base_name|size|format]]` wiki-link patterns via regex. Downloads missing images from S3 to `.images/` with fallback to `original` size. Skips cached files, ignores hidden directories and binary files. 10 unit tests.

- **MCP server** (`crates/mcp-server/`): Standalone binary implementing the Model Context Protocol over stdio and HTTP+SSE transport (axum). Exposes resources `image-bucket://catalog` and `image-bucket://{name}/metadata`, plus tools `list_images`, `get_image_info`, `search_images`, `resolve_wiki_link`, and `download_image`. Reads `.im.toml` config from the working directory.

- **`@image-bucket/core`** (`packages/core/`): TypeScript zero-dependency package providing `ImageClient(baseUrl)` — constructs public URLs for image variants (`{baseUrl}/{name}-{size}.{format}`), fetches JSON metadata and YAML catalog from the public bucket.

- **`@image-bucket/react`** (`packages/react/`): `<ImageClientProvider>`, `<Image base="..." />`, `useImage()` hook — all wrapping the core client.

- **`@image-bucket/svelte`** (`packages/svelte/`): `setClient()`, `<Image base="..." />` Svelte component, `createImageStore()` reactive store.

- **`@image-bucket/solid`** (`packages/solid/`): `<ImageClientProvider>`, `<Image base="..." />`, `createImage()` primitive using Solid signals and resources.

- **`image-bucket-leptos`** (`crates/leptos/`): Rust WASM crate providing `<ImageClientProvider base_url="...">`, `<Image base="..." />`, and `use_image()` hook — makes direct HTTP requests via `gloo-net` to the public bucket URL.

---

## Phase 9 — Hardening, Workspace Modularization & SVG Sprites

**Why:** As the project expanded to include a CLI, MCP server, and GUI tray app, keeping all logic inside `crates/cli` created tight coupling. The codebase also needed stricter lint/error-handling hygiene and integrated SVG sprite sheet generation.

**How:**

- **Error handling & lint cleanup** (`8fb598a`, `2ce2737`): Replaced `unwrap()` calls with proper error propagation (and `expect()` in tests) and resolved Clippy `pedantic`, `nursery`, and `cargo` lints workspace-wide.

- **Upload observability & audit fixes** (`83fddf2`, `fdcac1c`): Improved image upload processing and observability, fixed audit issues, expanded test coverage, and introduced the initial `crates/tray` GPUI crate and assets.

- **Modular workspace crates** (`87a3bb9`): Split shared functionality out of `crates/cli` into focused crates — `crates/core` (`image-bucket-core`), `crates/transcoder` (`image-bucket-transcoder`), and `crates/uploader` (`image-bucket-uploader`) — leaving `crates/cli` as a thin `im` entrypoint with re-exports.

- **SVG sprite integration** (`87a3bb9`): Added `crates/svg-sprite` (`image-bucket-svg`) for parsing, normalizing, sanitizing, and watching SVGs, exposed via `im sprite build [--upload]` and `im sprite watch`.

---

## Phase 10 — GPUI Tray App, GPU Transcoding, Static-First SDKs & CI/Release (`v0.1.0-alpha-0`)

**Why:** Needed a functional desktop tray experience backed by the real bucket manager, faster transcoding, simpler static-first frontend SDK usage, and automated CI/release builds for macOS and Windows.

**How:**

- **GPUI tray app wiring & QAT** (`e5eb885`, `d4dde2f`): Connected the `crates/tray` GPUI frontend (`assets`, `upload`, and `settings` views) to the bucket manager backend (`backend.rs`, `state.rs`) and added GPUI QAT integration tests (`crates/tray/tests/gpui_qat.rs`).

- **GPU transcoding & CLI/MCP ergonomics** (`85d87bd`): Added GPU-accelerated transcoding (`crates/transcoder/src/gpu.rs`) alongside CLI and MCP server usability improvements.

- **Static-first frontend SDKs** (`85d87bd`, `c8cf1cc`): Updated `@image-bucket/core`, `@image-bucket/react`, `@image-bucket/solid`, and `@image-bucket/svelte` for static-first image resolution, added workspace `packages/package.json`, and documented SolidJS and Svelte examples in `README.md`.

- **CI & release workflows** (`4d1116a`, `dd2ed4c`): Added GitHub Actions CI (`.github/workflows/ci.yml`) and macOS/Windows release workflows (`.github/workflows/release.yml`), including `nasm` installation for `rav1e` on `x86_64` runners, and tagged `v0.1.0-alpha-0`.

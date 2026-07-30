# Image Bucket Manager — Implementation Plan

## Legend

- `[NEW]` — create a new file
- `[MOD]` — modify existing file
- `[NEW fn]` — new function in an existing file
- `[MOD fn]` — modify existing function
- `[TEST]` — add or update tests

---

## Step 0: Prep

- [x] Add dependencies to `Cargo.toml`:
  - `notify = "7"` (file watcher)
  - `notify-debouncer-mini = "0.5"` (debounced events)
  - `reqwest = { version = "0.12", features = ["json"] }` (AI API calls)
  - `toml = "0.8"` (config file parsing)
  - `tokio = { version = "1.44", features = ["full", "process"] }` (update existing)
- [x] Run `cargo check` to confirm new deps resolve

---

## Step 1: .im.toml Config Parsing + Env/Flag Merge

**Goal:** A config struct that merges three sources (CLI flags > .im.toml > env vars) so downstream code has a single `ResolvedConfig`.

### Files

#### `[NEW] src/config_file.rs`

Data types matching `.im.toml`:

```rust
// Top-level
pub struct FileConfig {
    pub bucket: Option<String>,
    pub region: Option<String>,         // default: "us-east-1"
    pub endpoint: Option<String>,       // default: "aws"
    pub sizes: Option<Vec<SizeEntry>>,
    pub ai: Option<AiConfig>,
}

pub struct SizeEntry {
    pub label: String,
    pub width: u32,
}

pub struct AiConfig {
    pub provider: Option<String>,       // "openai" | "gemini"
    pub api_key: Option<String>,
    pub remove_sensitive: Option<bool>,  // default: false
    pub keywords: Option<Vec<String>>,  // sensitive keywords to redact (e.g. ["Smith", "Jane"])
    pub describe: Option<bool>,         // default: false
}
```

Functions:

- `pub fn find_in_dir(dir: &Path) -> Option<PathBuf>` — looks for `.im.toml` inside `dir` (not parent dirs)
- `pub fn parse_file(path: &Path) -> Result<FileConfig>` — reads and deserializes TOML

#### `[MOD] src/config.rs`

Add a new struct:

```rust
pub struct CliOverrides {
    pub bucket: Option<String>,
    pub access_key: Option<String>,
    pub secret_key: Option<String>,
    pub region: Option<String>,
    pub endpoint: Option<String>,
    pub working_dir: Option<PathBuf>,
}
```

Add `ResolvedConfig` that merges all sources:

```rust
pub struct ResolvedConfig {
    pub bucket: String,
    pub access_key: String,
    pub secret_key: String,
    pub region: String,
    pub endpoint: String,
    pub working_dir: PathBuf,
    pub sizes: Vec<(String, u32)>,
    pub ai: Option<AiSettings>,
}

pub struct AiSettings {
    pub provider: AiProvider,
    pub api_key: String,
    pub remove_sensitive: bool,
    pub keywords: Vec<String>,
    pub describe: bool,
}

pub enum AiProvider {
    OpenAI,
    Gemini,
}
```

Function:

- `pub fn resolve_config(cli: CliOverrides, file: Option<FileConfig>, env: &EnvVars) -> ResolvedConfig` — merge logic with priority: CLI > file > env

The existing `BucketConfig::builder()` pattern stays. `ResolvedConfig` produces a `BucketConfig` via a `fn to_bucket_config(&self) -> BucketConfig`.

#### `[MOD] src/errors.rs`

Add variants if needed (e.g., `ConfigError(String)`).

### Tests

- [ ] `[TEST]` Parse a valid `.im.toml` from a string
- [ ] `[TEST]` Parse an `.im.toml` with AI block
- [ ] `[TEST]` Merge CLI overrides > file > env correctly
- [ ] `[TEST]` `find_in_dir` returns `None` when no `.im.toml` exists
- [ ] `[TEST]` `find_in_dir` returns path when `.im.toml` exists

### Verification

- [ ] `cargo test` passes
- [ ] `cargo check` passes

---

## Step 2: `folder.rs` — Folder Scanning & Lifecycle

**Goal:** A module that manages the `.images/` (or custom) working directory: scan for incoming files, move to `processed/` or `failed/` after upload.

### Files

#### `[NEW] src/folder.rs`

```rust
// Default relative path
pub const DEFAULT_DIR: &str = ".images";

// Subdirectory names
pub const PROCESSED_DIR: &str = "processed";
pub const FAILED_DIR: &str = "failed";

pub struct ImageFolder {
    pub root: PathBuf,
}

impl ImageFolder {
    pub fn new(root: PathBuf) -> Self;
    
    /// Ensure root/processed/failed exist, create if missing. Returns errors if paths exist as files.
    pub fn ensure_dirs(&self) -> Result<()>;

    /// Scan root for image files (non-recursive, skip processed/failed dirs).
    /// Returns sorted list of full paths.
    pub fn scan(&self) -> Result<Vec<PathBuf>>;

    /// Dry-run scan: same as scan but also returns metadata (file size, extension)
    /// so the CLI can display a preview table.
    pub fn scan_with_details(&self) -> Result<Vec<ImageEntry>>;

    /// Move file to processed/ subdirectory. Appends timestamp to avoid name collisions.
    pub fn move_to_processed(&self, path: &Path) -> Result<PathBuf>;

    /// Move file to failed/ subdirectory. Appends timestamp.
    pub fn move_to_failed(&self, path: &Path, error: &str) -> Result<PathBuf>;
}

pub struct ImageEntry {
    pub path: PathBuf,
    pub size: u64,
    pub extension: String,
}

/// Allowed image extensions
pub const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "avif", "tiff", "bmp"];

pub fn is_image_file(path: &Path) -> bool;
```

Timestamp appending format: `{stem}_{YYYYMMDD_HHMMSS}{ext}` using the current time at move time.

### Notes

- `ensure_dirs` should use `std::fs::create_dir_all`
- `scan` should skip entries starting with `.` (hidden files) and directories
- The move operations rename the file (same filesystem), not copy + delete

### Tests

- [ ] `[TEST]` `ensure_dirs` creates root/processed/failed
- [ ] `[TEST]` `ensure_dirs` is idempotent (run twice, no error)
- [ ] `[TEST]` `scan` returns only image files, excludes processed/failed
- [ ] `[TEST]` `scan` returns empty vec for empty folder
- [ ] `[TEST]` `move_to_processed` moves file and appends timestamp
- [ ] `[TEST]` `is_image_file` returns true for `.jpg`, `.png`; false for `.txt`
- [ ] `[TEST]` `scan_with_details` returns correct metadata

### Verification

- [ ] `cargo test` passes
- [ ] `cargo check` passes

---

## Step 3: `dry-run` Command

**Goal:** `im dry-run [--dir <path>]` scans the folder and prints a preview of what would be uploaded without actually doing anything. Must respect `.im.toml` if present.

### Files

#### `[MOD] src/main.rs` (or `[NEW] src/cli.rs`)

Extract command dispatch into a `cli.rs` module for cleanliness. The `Cli` struct and `Commands` enum live here.

Add new variant:

```rust
enum Commands {
    // ... existing Add, List, Delete ...
    
    /// Preview what would be uploaded without uploading
    DryRun {
        /// Working directory (default: .images)
        #[arg(long, default_value = ".images")]
        dir: PathBuf,
    },
}
```

#### `[MOD] src/lib.rs`

Export any new public items needed by the binary.

#### `[NEW fn] dry_run` in `cli.rs` or `main.rs`

Logic:

```rust
async fn run_dry_run(dir: &Path) -> Result<()> {
    // 1. Resolve config (find .im.toml in dir, merge with env)
    // 2. Create ImageFolder from dir
    // 3. Ensure dirs exist (warning if not, don't create in dry-run?)
    // 4. Scan for images
    // 5. For each image:
    //    a. Print: "[base_name]  [size]  [width]x[height]  →  [large/medium/original]"
    //    b. If AI enabled: note "AI detection + description enabled"
    // 6. Print summary: "N files found, ~X MB total"
    // 7. Print config summary: bucket, region, sizes, AI settings
}
```

Output format:

```
Dry run for: /path/to/.images
Config: bucket=my-bucket region=auto sizes=[large(1024), medium(512)]
AI: removal=on, describe=on, keywords=[Smith]

Files to upload:
  photo_a.jpg      (2.1 MB, 4000x3000) → original, large, medium
  photo_b.png      (0.8 MB, 1920x1080) → original, medium

Total: 2 files, 2.9 MB
```

### Cleanup (from existing commands)

- Rename `Add` → `Run` (or add both)
- Rename `Delete` → `Remove` (or add both)
- Keep backward compat aliases if desired

### Tests

- [ ] `[TEST]` Smoke test the output format (write a test that scans a temp dir)
- [ ] `[TEST]` Run with non-existent dir prints error

### Verification

- [ ] `cargo test` passes
- [ ] `cargo run -- dry-run` works with a test `.images/` dir
- [ ] `cargo run -- dry-run --dir /nonexistent` errors gracefully

---

## Step 4: `run` Command

**Goal:** `im run [--dir <path>]` scans the folder, uploads each image (using the existing `upload_image_variants` pipeline), and moves files to `processed/` or `failed/`.

### Files

#### `[NEW fn] run_upload` in `cli.rs` or `main.rs`

Logic:

```rust
async fn run_run(dir: &Path) -> Result<()> {
    // 1. Resolve config (file + env + overrides)
    // 2. Resolve config's BucketConfig
    // 3. Create S3 client from BucketConfig
    // 4. Create ImageFolder from dir
    // 5. ensure_dirs()
    // 6. Scan for images
    // 7. For each image:
    //    a. Upload via upload_image_variants()
    //    b. On success: move_to_processed()
    //    c. On error: move_to_failed(error message), print warning, continue
    // 8. Print summary: "Uploaded N, failed M"
}
```

- Use `OverridePolicy::Existing` (same as current behavior)
- Use the sizes from `ResolvedConfig.sizes` instead of hardcoded `[("large", 1024), ("medium", 512)]`
- Print file-by-file progress: `✓ photo_a.jpg → processed/`
- On error: `✗ photo_b.png → failed/: No metadata found for 'photo_b'`
- Continue on individual file errors (don't abort the whole batch)

### Changes to existing `process_directory`

The current `process_directory` in `lib.rs` hardcodes sizes and policy. Either:

- Deprecate it (add `#[deprecated]`) and update its callers
- Or have it delegate to the new `run_upload` logic

Since `process_directory` is public API, deprecate it and create a new public `run_batch` or similar.

### Tests

- [ ] `[TEST]` Upload a single file from `.images/`, verify it ends up in `processed/`
- [ ] `[TEST]` Upload with one success and one failure, verify `processed/` and `failed/` both populated
- [ ] `[TEST]` Empty folder = success with `Nothing to upload` message

### Verification

- [ ] `cargo test` passes
- [ ] Integration: create `.images/` with a test image, run `cargo run -- run`, verify:
  - Image is uploaded to mock (once tests support it) or printed console output
  - File is moved to `processed/`
- [ ] Run `cargo run -- run` again with no new files → prints "Nothing to upload"

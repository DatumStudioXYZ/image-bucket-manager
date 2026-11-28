# Image Bucket Manager

A Rust CLI tool and library for processing images into AVIF/WebP variants, uploading them to S3-compatible storage, and managing metadata — with configurable working directories, batch processing, and file watching.

## CLI Usage

```bash
# Upload images from a directory (default: .images/)
im run [--dir <path>]

# Preview what would be uploaded without uploading
im dry-run [--dir <path>]

# Watch a directory and upload new images automatically
im watch [--dir <path>]

# List images in the bucket
im list [prefix]

# Delete an image and all its variants
im delete <base-name>

# Validate and print resolved config
im config-check [--dir <path>]
```

### Global flags

```
--bucket <name>       S3 bucket (env: IMAGE_BUCKET)
--access-key <key>    AWS access key (env: AWS_ACCESS_KEY_ID)
--secret-key <key>    AWS secret key (env: AWS_SECRET_ACCESS_KEY)
--region <region>     AWS region (env: AWS_REGION, default: us-east-1)
--endpoint <url>      S3 endpoint (env: S3_ENDPOINT, default: aws)
```

## Configuration

CLI flags, `.im.toml`, and environment variables are merged with priority: **CLI > `.im.toml` > env**.

```toml
# .im.toml — place in your working directory
bucket = "my-bucket"
region = "auto"
endpoint = "https://s3.custom.com"

[[sizes]]
label = "large"
width = 1024

[[sizes]]
label = "medium"
width = 512

[ai]
provider = "openai"
api_key = "sk-..."
remove_sensitive = true
keywords = ["Smith", "Jane"]
describe = true
```

## Working Directory Lifecycle

The tool operates on a working directory (default `.images/`) with this structure:

```
.images/
├── photo.jpg          # incoming files — drop here
├── processed/         # successfully uploaded files (timestamped)
└── failed/            # failed uploads (with .error sidecar)
```

- `run` scans the root, uploads each image, and moves files to `processed/` or `failed/`.
- `watch` does the same continuously — monitors for new files with a 2-second debounce.
- `dry-run` previews without uploading or moving anything.

## Image Processing

- Resize with Lanczos3 filter
- Outputs AVIF and WebP for every requested size
- Always includes an `"original"` size variant at full resolution
- Skips a size if `target_width >= original_width`

## Hashing

BLAKE3 → first 6 bytes → Crockford base32 → 10-character string.

## Metadata

- Per-image JSON uploaded as `{base_name}.json`
- Central YAML catalog at `picture.yml` (list of `{base_name, hash}` records)

## Override Policy

- `OverridePolicy::None` (default) — errors if `{base_name}.json` already exists.
- `OverridePolicy::Existing` — deletes all existing variants + JSON before uploading.

## Library

The crate exposes a public API for programmatic use:

- `upload_image_variants` — process a single image and upload all variants
- `run_batch` — scan a directory and upload all images with file lifecycle
- `resolve_config` — merge CLI, file, and env config sources
- `BucketConfig` / `ResolvedConfig` — typed configuration with typestate builder

```rust
use image_uploader::{run_batch, BucketConfig, create_aws_s3_client};

let config = BucketConfig::builder()
    .bucket("my-bucket")
    .access_key("key")
    .secret_key("secret")
    .build();

let client = create_aws_s3_client(&config).await?;
let (uploaded, failed) = run_batch(".images", &client, &[("large", 1024)]).await?;
println!("Uploaded {uploaded}, failed {failed}");
```

## MCP Server

`image-bucket-mcp` exposes your bucket catalog, metadata, wiki-link resolution, and downloads over MCP (`stdio`, `http`, or `both`).

Add it to your MCP client config (Claude Desktop, Cursor, Antigravity, etc.):

```json
{
  "mcpServers": {
    "image-bucket": {
      "command": "image-bucket-mcp",
      "args": ["--transport", "stdio", "--dir", "/path/to/your/project"],
      "env": {
        "IMAGE_BUCKET": "my-bucket",
        "AWS_ACCESS_KEY_ID": "your-access-key",
        "AWS_SECRET_ACCESS_KEY": "your-secret-key",
        "AWS_REGION": "auto",
        "S3_ENDPOINT": "https://s3.custom.com"
      }
    }
  }
}
```

If `.im.toml` is already in `--dir`, you only need the credentials in `env`.

## Frontend SDKs (Static-First)

`@image-bucket/core` (plus `@image-bucket/react`, `@image-bucket/solid`, `@image-bucket/svelte`) supports passing a build-time `manifest` so URLs, `<picture>` sources, and metadata resolve synchronously with zero runtime lookups:

### React

```tsx
import { ImageClientProvider, Image } from "@image-bucket/react";
import manifest from "./image-manifest.json";

export function App() {
  return (
    <ImageClientProvider baseUrl="https://images.example.com" manifest={manifest}>
      <Image base="hero" size="large" formats={["avif", "webp"]} alt="Hero" />
    </ImageClientProvider>
  );
}
```

### SolidJS

```tsx
import { ImageClientProvider, Image } from "@image-bucket/solid";
import manifest from "./image-manifest.json";

export function App() {
  return (
    <ImageClientProvider baseUrl="https://images.example.com" manifest={manifest}>
      <Image base="hero" size="large" formats={["avif", "webp"]} alt="Hero" />
    </ImageClientProvider>
  );
}
```

### Svelte

```svelte
<script lang="ts">
  import { setClient, Image } from "@image-bucket/svelte";
  import manifest from "./image-manifest.json";

  setClient({
    baseUrl: "https://images.example.com",
    manifest,
  });
</script>

<Image base="hero" size="large" formats={["avif", "webp"]} alt="Hero" />
```

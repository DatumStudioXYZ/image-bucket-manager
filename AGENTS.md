# AGENTS.md — image-bucket-manager

## Project structure

Cargo workspace with 3 crates + npm monorepo under `packages/`.

```
Cargo.toml              # virtual workspace
crates/
├── cli/                # image_uploader — CLI + library (src/, tests/)
│   ├── Cargo.toml
│   ├── src/
│   │   ├── main.rs
│   │   ├── lib.rs
│   │   ├── bucket_client.rs
│   │   ├── cli.rs
│   │   ├── config.rs
│   │   ├── config_file.rs
│   │   ├── errors.rs
│   │   ├── extract.rs        # [[wiki link]] scanner
│   │   ├── folder.rs
│   │   ├── hash_utils.rs
│   │   ├── image.rs
│   │   ├── image_processor.rs
│   │   ├── init.rs
│   │   ├── metadata.rs
│   │   └── uploader.rs
│   └── tests/
│       └── integration.rs
├── mcp-server/         # image-bucket-mcp — MCP server binary
│   ├── Cargo.toml
│   └── src/
│       ├── main.rs
│       ├── protocol.rs
│       └── transport.rs
└── leptos/             # image-bucket-leptos — Leptos WASM crate
    ├── Cargo.toml
    └── src/
        ├── lib.rs
        ├── client.rs
        ├── components.rs
        └── hooks.rs
packages/
├── core/               # @image-bucket/core — TS types + URL resolution
│   ├── package.json
│   ├── tsconfig.json
│   └── src/
│       ├── index.ts
│       ├── types.ts
│       └── client.ts
├── react/              # @image-bucket/react — <Image>, useImage
│   ├── package.json
│   ├── tsconfig.json
│   └── src/
│       ├── index.ts
│       ├── ImageClientContext.tsx
│       ├── Image.tsx
│       └── useImage.ts
├── svelte/             # @image-bucket/svelte — <Image>, stores
│   ├── package.json
│   ├── tsconfig.json
│   └── src/
│       ├── index.ts
│       ├── client.ts
│       ├── Image.svelte
│       └── useImage.ts
└── solid/              # @image-bucket/solid — <Image>, createImage
    ├── package.json
    ├── tsconfig.json
    └── src/
        ├── index.tsx
        ├── ImageClientProvider.tsx
        ├── Image.tsx
        └── createImage.ts
```

## Entrypoints

- **CLI**: `cargo run -- [args]` or `cargo run -p image_uploader -- [args]`
- **MCP server**: `cargo run -p image-bucket-mcp -- [args]`
- **Library**: `image_uploader` crate in `crates/cli/`

## Key public API (crates/cli/src/lib.rs)

- `upload_image_variants(path, client, sizes, override_policy)` — core upload
- `run_batch(dir, client, sizes)` — batch upload with ImageFolder
- `BucketConfig::builder()` — typestate builder (requires bucket, access_key, secret_key)
- `resolve_config()` — merges CLI > .im.toml > env > defaults
- `extract::download_wiki_images(client, paths, size, format, output)` — wiki link downloader

## Tests

- `cargo test --workspace` — runs all tests (63 tests). No external services required.
- Dev-deps `s3s`, `s3s-aws`, `s3s-fs` present for testing.

## Image processing

- Resize with Lanczos3 filter.
- Outputs AVIF and WebP for every size.
- Always includes an "original" size variant.
- Skips a size if `target_width >= original_width`.

## Hashing

BLAKE3 → first 6 bytes → Crockford base32 → 10-character string. See `crates/cli/src/hash_utils.rs`.

## Metadata

- Per-image JSON uploaded as `{base_name}.json`.
- Central YAML catalog at `picture.yml` (list of `{base_name, hash}` records).

## OverridePolicy

- `OverridePolicy::None` (default) — errors if `{base_name}.json` already exists.
- `OverridePolicy::Existing` — deletes all existing variants + JSON before uploading.

## CLI commands

| Command | Description |
|---------|-------------|
| `im add <paths>` | Upload files/directories |
| `im list [prefix]` | List images in bucket |
| `im delete <base_name>` | Delete image and variants |
| `im init` | Interactive .im.toml wizard |
| `im run --dir .images` | Batch upload with file lifecycle |
| `im watch --dir .images` | File watcher (2s debounce) |
| `im extract [paths]` | Scan for [[wiki links]], download to .images/ |

## MCP server

`image-bucket-mcp --transport stdio|http|both --port 3100`

Resources:
- `image-bucket://catalog` — picture.yml as JSON
- `image-bucket://{name}/metadata` — per-image JSON metadata

Tools:
- `list_images`, `get_image_info`, `search_images`, `resolve_wiki_link`, `download_image`

## Frontend packages

All TS packages share `@image-bucket/core` which provides `ImageClient(baseUrl)`:
- `client.url(baseName, {size?, format?})` → public URL
- `client.metadata(baseName)` → JSON metadata
- `client.catalog()` → picture.yml entries
- `client.searchCatalog(query)` → filtered search

Framework packages:
- **React**: `<ImageClientProvider baseUrl="...">`, `<Image base="..." />`, `useImage()`
- **Svelte**: `setClient(url)`, `<Image base="..." />`, `createImageStore()`
- **Solid**: `<ImageClientProvider baseUrl="...">`, `<Image base="..." />`, `createImage()`
- **Leptos**: `<ImageClientProvider base_url="...">`, `<Image base="..." />`, `use_image()`

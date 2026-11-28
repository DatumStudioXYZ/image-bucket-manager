export interface StaticManifest {
  /** Preloaded catalog entries (from picture.yml at build time). */
  catalog?: CatalogEntry[];
  /** Preloaded per-image metadata keyed by base_name (from {base_name}.json at build time). */
  metadata?: Record<string, ImageMetadata>;
}

export interface ImageClientConfig {
  /** Public base URL for the bucket (e.g. https://images.example.com) */
  baseUrl: string;
  /** Optional static manifest for zero-lookup SSG / build-time rendering. */
  manifest?: StaticManifest;
  /** Default size variant when omitted (default: "original"). */
  defaultSize?: string;
  /** Default image format when omitted (default: "webp"). */
  defaultFormat?: string;
}

export interface PictureSource {
  type: string;
  srcSet: string;
  format: string;
}

export interface CatalogEntry {
  base_name: string;
  hash: string;
}

export interface ImageInfo {
  key: string;
  size: string;
  format: string;
}

export interface ImageMetadata {
  original_hash: string;
  images: ImageInfo[];
}

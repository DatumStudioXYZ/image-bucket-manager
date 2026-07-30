export interface ImageClientConfig {
  /** Public base URL for the bucket (e.g. https://images.example.com) */
  baseUrl: string;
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

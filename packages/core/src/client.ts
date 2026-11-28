import {
  CatalogEntry,
  ImageClientConfig,
  ImageMetadata,
  PictureSource,
  StaticManifest,
} from "./types.js";

const DEFAULT_SIZE = "original";
const DEFAULT_FORMAT = "webp";

export class ImageClient {
  private baseUrl: string;
  private manifest?: StaticManifest;
  private defaultSize: string;
  private defaultFormat: string;

  constructor(config: ImageClientConfig) {
    this.baseUrl = config.baseUrl.replace(/\/+$/, "");
    this.manifest = config.manifest;
    this.defaultSize = config.defaultSize ?? DEFAULT_SIZE;
    this.defaultFormat = config.defaultFormat ?? DEFAULT_FORMAT;
  }

  /** Synchronously read preloaded metadata from the static manifest (no network). */
  staticMetadata(baseName: string): ImageMetadata | undefined {
    return this.manifest?.metadata?.[baseName];
  }

  /** Synchronously read the preloaded catalog from the static manifest (no network). */
  staticCatalog(): CatalogEntry[] | undefined {
    return this.manifest?.catalog;
  }

  /** Construct the public URL for an image variant (synchronous, static-friendly). */
  url(
    baseName: string,
    options?: { size?: string; format?: string },
  ): string {
    const size = options?.size ?? this.defaultSize;
    const format = options?.format ?? this.defaultFormat;

    const meta = this.staticMetadata(baseName);
    if (meta) {
      const exact = meta.images.find(
        (img) => img.size === size && img.format === format,
      );
      if (exact) {
        return `${this.baseUrl}/${exact.key.replace(/^\/+/, "")}`;
      }
    }

    return `${this.baseUrl}/${baseName}-${size}.${format}`;
  }

  /**
   * Build `<source>` descriptors for a static `<picture>` element (synchronous, no network).
   * When static metadata is present, only formats available for that image/size are emitted.
   */
  sources(
    baseName: string,
    options?: { size?: string; formats?: string[] },
  ): PictureSource[] {
    const size = options?.size ?? this.defaultSize;
    const formats = options?.formats ?? ["avif", "webp"];
    const meta = this.staticMetadata(baseName);

    const resolvedFormats = meta
      ? formats.filter((fmt) =>
          meta.images.some((img) => img.size === size && img.format === fmt),
        )
      : formats;

    return resolvedFormats.map((format) => ({
      format,
      type: `image/${format}`,
      srcSet: this.url(baseName, { size, format }),
    }));
  }

  /** Fetch per-image JSON metadata (returns static manifest entry immediately if present). */
  async metadata(baseName: string): Promise<ImageMetadata> {
    const preloaded = this.staticMetadata(baseName);
    if (preloaded) return preloaded;

    const url = `${this.baseUrl}/${baseName}.json`;
    const res = await fetch(url);
    if (!res.ok) {
      throw new Error(
        `Failed to fetch metadata for '${baseName}': ${res.status} ${res.statusText}`,
      );
    }
    return res.json() as Promise<ImageMetadata>;
  }

  /** Fetch and parse the central YAML catalog (returns static manifest immediately if present). */
  async catalog(): Promise<CatalogEntry[]> {
    const preloaded = this.staticCatalog();
    if (preloaded) return preloaded;

    const url = `${this.baseUrl}/picture.yml`;
    const res = await fetch(url);
    if (!res.ok) {
      if (res.status === 404) return [];
      throw new Error(
        `Failed to fetch catalog: ${res.status} ${res.statusText}`,
      );
    }
    const yaml = await res.text();
    const { load } = await import("js-yaml");
    const data = load(yaml);
    if (!Array.isArray(data)) return [];
    return data as CatalogEntry[];
  }

  /** Search the catalog for images matching a query (client-side filter). */
  async searchCatalog(query: string): Promise<CatalogEntry[]> {
    const entries = await this.catalog();
    const q = query.toLowerCase();
    return entries.filter((e) => e.base_name.toLowerCase().includes(q));
  }
}

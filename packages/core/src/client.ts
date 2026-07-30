import { CatalogEntry, ImageClientConfig, ImageMetadata } from "./types.js";

const DEFAULT_SIZE = "original";
const DEFAULT_FORMAT = "webp";

export class ImageClient {
  private baseUrl: string;

  constructor(config: ImageClientConfig) {
    this.baseUrl = config.baseUrl.replace(/\/+$/, "");
  }

  /** Construct the public URL for an image variant. */
  url(
    baseName: string,
    options?: { size?: string; format?: string },
  ): string {
    const size = options?.size ?? DEFAULT_SIZE;
    const format = options?.format ?? DEFAULT_FORMAT;
    return `${this.baseUrl}/${baseName}-${size}.${format}`;
  }

  /** Fetch per-image JSON metadata from the bucket. */
  async metadata(baseName: string): Promise<ImageMetadata> {
    const url = `${this.baseUrl}/${baseName}.json`;
    const res = await fetch(url);
    if (!res.ok) {
      throw new Error(
        `Failed to fetch metadata for '${baseName}': ${res.status} ${res.statusText}`,
      );
    }
    return res.json() as Promise<ImageMetadata>;
  }

  /** Fetch and parse the central YAML catalog (picture.yml). */
  async catalog(): Promise<CatalogEntry[]> {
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

import { derived, type Readable } from "svelte/store";
import { getClient } from "./client.js";

export interface ImageState {
  url: string;
}

export function createImageStore(
  baseName: string,
  options?: { size?: string; format?: string },
): Readable<ImageState> {
  const client = getClient();
  const url = client.url(baseName, options);

  return derived([], () => ({
    url,
  }));
}

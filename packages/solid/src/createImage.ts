import { createResource } from "solid-js";
import { useImageClient } from "./ImageClientProvider.jsx";
import type { ImageMetadata } from "@image-bucket/core";

export function createImage(
  baseName: () => string,
  options?: { size?: string; format?: string },
) {
  const client = useImageClient();

  const url = () => client.url(baseName(), options);

  const [metadata] = createResource(baseName, (name) =>
    client.metadata(name),
  );

  return { url, metadata };
}

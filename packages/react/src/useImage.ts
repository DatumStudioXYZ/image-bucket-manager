import { useCallback, useEffect, useState } from "react";
import { useImageClient } from "./ImageClientContext.js";
import type { ImageMetadata } from "@image-bucket/core";

export interface UseImageResult {
  url: string;
  metadata: ImageMetadata | null;
  isLoading: boolean;
  error: string | null;
}

export function useImage(
  baseName: string,
  options?: { size?: string; format?: string },
): UseImageResult {
  const client = useImageClient();
  const url = client.url(baseName, options);

  const [metadata, setMetadata] = useState<ImageMetadata | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setIsLoading(true);
    setError(null);

    client
      .metadata(baseName)
      .then((m) => {
        if (!cancelled) {
          setMetadata(m);
          setIsLoading(false);
        }
      })
      .catch((e: unknown) => {
        if (!cancelled) {
          setError(e instanceof Error ? e.message : String(e));
          setIsLoading(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [client, baseName]);

  return { url, metadata, isLoading, error };
}

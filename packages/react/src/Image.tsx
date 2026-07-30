import type { ImgHTMLAttributes } from "react";
import { useImage } from "./useImage.js";

export interface ImageProps
  extends Omit<ImgHTMLAttributes<HTMLImageElement>, "src"> {
  base: string;
  size?: string;
  format?: string;
}

export function Image({ base, size, format, ...imgProps }: ImageProps) {
  const { url, isLoading, error } = useImage(base, { size, format });

  if (error) {
    return <span data-error>{error}</span>;
  }

  return <img {...imgProps} src={isLoading ? undefined : url} alt={imgProps.alt ?? base} />;
}

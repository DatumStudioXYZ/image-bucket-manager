import type { ImgHTMLAttributes } from "react";
import { useImageClient } from "./ImageClientContext.js";

export interface ImageProps
  extends Omit<ImgHTMLAttributes<HTMLImageElement>, "src"> {
  base: string;
  size?: string;
  format?: string;
}

export function Image({ base, size, format, ...imgProps }: ImageProps) {
  const client = useImageClient();
  const src = client.url(base, { size, format });

  return <img {...imgProps} src={src} alt={imgProps.alt ?? base} />;
}

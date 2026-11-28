import type { ImgHTMLAttributes } from "react";
import { useImageClient } from "./ImageClientContext.js";

export interface ImageProps
  extends Omit<ImgHTMLAttributes<HTMLImageElement>, "src"> {
  base: string;
  size?: string;
  format?: string;
  /** Optional list of formats (e.g. ["avif", "webp"]) to render a static `<picture>` element. */
  formats?: string[];
}

export function Image({
  base,
  size,
  format,
  formats,
  ...imgProps
}: ImageProps) {
  const client = useImageClient();
  const src = client.url(base, { size, format });
  const alt = imgProps.alt ?? base;

  if (formats && formats.length > 0) {
    const sources = client.sources(base, { size, formats });
    return (
      <picture>
        {sources.map((s) => (
          <source key={s.format} type={s.type} srcSet={s.srcSet} />
        ))}
        <img {...imgProps} src={src} alt={alt} />
      </picture>
    );
  }

  return <img {...imgProps} src={src} alt={alt} />;
}

import type { JSX } from "solid-js";
import { useImageClient } from "./ImageClientProvider.jsx";

export interface ImageProps
  extends Omit<JSX.ImgHTMLAttributes<HTMLImageElement>, "src"> {
  base: string;
  size?: string;
  format?: string;
}

export function Image(props: ImageProps) {
  const client = useImageClient();
  const src = () => client.url(props.base, {
    size: props.size,
    format: props.format,
  });

  return <img {...props} src={src()} alt={props.alt ?? props.base} />;
}

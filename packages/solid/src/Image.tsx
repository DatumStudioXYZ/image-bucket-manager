import { For, Show, splitProps, type JSX } from "solid-js";
import { useImageClient } from "./ImageClientProvider.jsx";

export interface ImageProps
  extends Omit<JSX.ImgHTMLAttributes<HTMLImageElement>, "src"> {
  base: string;
  size?: string;
  format?: string;
  /** Optional list of formats (e.g. ["avif", "webp"]) to render a static `<picture>` element. */
  formats?: string[];
}

export function Image(props: ImageProps) {
  const [local, imgProps] = splitProps(props, ["base", "size", "format", "formats"]);
  const client = useImageClient();
  const src = () =>
    client.url(local.base, {
      size: local.size,
      format: local.format,
    });
  const sources = () =>
    local.formats && local.formats.length > 0
      ? client.sources(local.base, { size: local.size, formats: local.formats })
      : [];

  return (
    <Show
      when={sources().length > 0}
      fallback={<img {...imgProps} src={src()} alt={imgProps.alt ?? local.base} />}
    >
      <picture>
        <For each={sources()}>
          {(s) => <source type={s.type} srcset={s.srcSet} />}
        </For>
        <img {...imgProps} src={src()} alt={imgProps.alt ?? local.base} />
      </picture>
    </Show>
  );
}

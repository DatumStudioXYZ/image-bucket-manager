import { createContext, useContext, type JSX, type Accessor } from "solid-js";
import { ImageClient, type ImageClientConfig } from "@image-bucket/core";

const ImageClientContext = createContext<ImageClient>();

export function ImageClientProvider(
  props: ImageClientConfig & { children: JSX.Element },
) {
  const { baseUrl, children } = props;
  const client = new ImageClient({ baseUrl });
  return (
    <ImageClientContext.Provider value={client}>
      {children}
    </ImageClientContext.Provider>
  );
}

export function useImageClient(): ImageClient {
  const client = useContext(ImageClientContext);
  if (!client) {
    throw new Error(
      "useImageClient must be used within an <ImageClientProvider>",
    );
  }
  return client;
}

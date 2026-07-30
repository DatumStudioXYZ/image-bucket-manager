import { createContext, useContext, type ReactNode } from "react";
import { ImageClient, type ImageClientConfig } from "@image-bucket/core";

const ImageClientContext = createContext<ImageClient | null>(null);

export function ImageClientProvider({
  children,
  ...config
}: ImageClientConfig & { children: ReactNode }) {
  const client = new ImageClient(config);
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

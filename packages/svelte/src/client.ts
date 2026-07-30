import { writable, type Writable } from "svelte/store";
import { ImageClient } from "@image-bucket/core";

let currentClient: Writable<ImageClient | null> = writable(null);

export function setClient(baseUrl: string) {
  currentClient.set(new ImageClient({ baseUrl }));
}

export function getClient(): ImageClient {
  let client: ImageClient | null = null;
  currentClient.subscribe((c) => { client = c; })();
  if (!client) {
    throw new Error("setClient() must be called before using image-bucket components");
  }
  return client;
}

export { currentClient as clientStore };

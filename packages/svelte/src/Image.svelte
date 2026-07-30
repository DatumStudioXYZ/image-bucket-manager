<script lang="ts">
  import { getClient } from "./client.js";

  export let base: string;
  export let size: string = "original";
  export let format: string = "webp";
  export let alt: string = base;

  const client = getClient();
  $: src = client.url(base, { size, format });
</script>

<img {src} {alt} />

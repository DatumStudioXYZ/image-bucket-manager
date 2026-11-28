<script lang="ts">
  import { getClient } from "./client.js";

  export let base: string;
  export let size: string | undefined = undefined;
  export let format: string | undefined = undefined;
  export let formats: string[] | undefined = undefined;
  export let alt: string = base;

  const client = getClient();
  $: src = client.url(base, { size, format });
  $: sources = formats && formats.length > 0 ? client.sources(base, { size, formats }) : [];
</script>

{#if sources.length > 0}
  <picture>
    {#each sources as s (s.format)}
      <source type={s.type} srcset={s.srcSet} />
    {/each}
    <img {src} {alt} />
  </picture>
{:else}
  <img {src} {alt} />
{/if}

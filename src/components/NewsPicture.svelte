<script lang="ts">
  // One picture of the News page. The Rust side downloads, checks and keeps it; it is asked for when it comes near the
  // screen. A picture that cannot be loaded (offline) leaves only its text.
  import { api } from "../lib/api";
  import { fade } from "svelte/transition";

  let { version, note, alt, open }: { version: string; note: number; alt: string; open: (src: string) => void } = $props();
  let src = $state("");
  let failed = $state(false);

  function near(node: HTMLElement) {
    const watch = new IntersectionObserver(
      (seen) => {
        if (!seen.some((s) => s.isIntersecting)) return;
        watch.disconnect();
        api.newsPicture(version, note).then((data) => (src = data), () => (failed = true));
      },
      { rootMargin: "400px" },
    );
    watch.observe(node);
    return { destroy: () => watch.disconnect() };
  }
</script>

{#if !failed}
  <button class="shot" use:near onclick={() => src && open(src)} aria-label={`Larger: ${alt}`}>
    {#if src}<img {src} {alt} in:fade={{ duration: 160 }} />{/if}
  </button>
{/if}

<style>
  .shot {
    display: block;
    width: 100%;
    aspect-ratio: 16 / 9;
    padding: 0;
    border: 0;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--surface-2);
    cursor: zoom-in;
  }
  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    transition: filter 0.15s;
  }
  .shot:hover img {
    filter: brightness(1.1);
  }
  .shot:focus-visible {
    outline: 2px solid var(--lavender);
    outline-offset: 2px;
  }
</style>

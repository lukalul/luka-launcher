<script lang="ts">
  import type { Snippet } from "svelte";
  import { fade, scale } from "svelte/transition";
  import X from "@lucide/svelte/icons/x";
  let { title, width = 460, close, children }: { title: string; width?: number; close: () => void; children: Snippet } = $props();
</script>

<div class="shade" role="presentation" onpointerdown={(e) => e.target === e.currentTarget && close()} transition:fade={{ duration: 120 }}>
  <div class="dialog" role="dialog" aria-label={title} style:width={`${width}px`} in:scale={{ start: 0.97, duration: 160 }}>
    <header><h2>{title}</h2><button aria-label="Close" onclick={close}><X size={16} /></button></header>
    {@render children()}
  </div>
</div>

<style>
  .shade { position: fixed; inset: var(--titlebar) 0 0; z-index: 60; display: grid; place-items: center; background: rgba(8, 8, 10, 0.7); }
  .dialog { max-width: calc(100vw - 32px); max-height: calc(100% - 32px); overflow: auto; padding: 14px 18px 18px; border: 1px solid var(--border-strong); border-radius: 10px; background: var(--surface-1); box-shadow: 0 16px 48px rgba(0, 0, 0, 0.5); }
  header { display: flex; justify-content: space-between; align-items: center; margin-bottom: 14px; }
  h2 { font-size: 15px; }
  header button { display: grid; place-items: center; width: 28px; height: 28px; border: 0; border-radius: 6px; background: none; color: var(--text-2); }
  header button:hover { background: var(--surface-3); color: var(--text); }
</style>

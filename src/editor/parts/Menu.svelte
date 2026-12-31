<script module lang="ts">
  export type Item = "-" | { label: string; keys?: string; on?: boolean; run: () => void };
</script>

<script lang="ts">
  import { fade } from "svelte/transition";
  import Check from "@lucide/svelte/icons/check";
  let { x, y, items, close }: { x: number; y: number; items: Item[]; close: () => void } = $props();
  let w = $state(0), h = $state(0);
  const marks = $derived(items.some((i) => i !== "-" && i.on !== undefined));
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && close()} onblur={close} />
<div class="shade" role="presentation" onpointerdown={close} oncontextmenu={(e) => { e.preventDefault(); close(); }}></div>
<div class="menu" role="menu" bind:clientWidth={w} bind:clientHeight={h} style:left={`${Math.min(x, innerWidth - w - 8)}px`} style:top={`${Math.min(y, innerHeight - h - 8)}px`} in:fade={{ duration: 80 }}>
  {#each items as i, n (n)}
    {#if i === "-"}<hr />{:else}
      <button role={i.on === undefined ? "menuitem" : "menuitemcheckbox"} aria-checked={i.on} onclick={() => { close(); i.run(); }}>{#if marks}<em>{#if i.on}<Check size={13} />{/if}</em>{/if}<span>{i.label}</span>{#if i.keys}<kbd>{i.keys}</kbd>{/if}</button>
    {/if}
  {/each}
</div>

<style>
  .shade { position: fixed; inset: 0; z-index: 90; }
  .menu { position: fixed; z-index: 91; min-width: 210px; padding: 5px; border: 1px solid var(--border-strong); border-radius: 8px; background: var(--surface-1); box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5); }
  em { width: 14px; margin-right: -14px; display: grid; place-items: center; color: var(--lavender); }
  span { flex: 1; }
  button { display: flex; align-items: center; gap: 24px; width: 100%; height: 28px; padding: 0 9px; border: 0; border-radius: 6px; background: none; text-align: left; font-size: 12.5px; }
  button:hover { background: var(--surface-3); }
  kbd { font: inherit; font-size: 11px; color: var(--text-3); }
  hr { margin: 5px 4px; border: 0; border-top: 1px solid var(--border-strong); }
</style>

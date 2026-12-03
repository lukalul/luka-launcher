<script lang="ts">
  // A centred dialog over a dimmed window. Escape and the backdrop close it unless `locked`.
  import type { Snippet } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { reduced } from "../lib/motion";

  let {
    title,
    onclose,
    locked = false,
    width = 440,
    children,
    actions,
  }: {
    title: string;
    onclose: () => void;
    locked?: boolean;
    width?: number;
    children: Snippet;
    actions?: Snippet;
  } = $props();

  const d = (ms: number) => (reduced() ? 0 : ms);
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && !locked && onclose()} />

<div class="backdrop" transition:fade={{ duration: d(160) }} onclick={() => !locked && onclose()} role="presentation"></div>
<div class="wrap" role="presentation">
  <div class="panel" role="dialog" aria-modal="true" aria-label={title} style:width={`${width}px`} transition:scale={{ start: 0.98, duration: d(180), easing: cubicOut }}>
    <h2>{title}</h2>
    <div class="body">{@render children()}</div>
    {#if actions}
      <div class="actions">{@render actions()}</div>
    {/if}
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 3, 6, 0.62);
    z-index: 40;
  }
  .wrap {
    position: fixed;
    inset: 0;
    display: grid;
    place-items: center;
    z-index: 41;
    pointer-events: none;
  }
  .panel {
    pointer-events: auto;
    max-width: calc(100vw - 64px);
    max-height: calc(100vh - 96px);
    overflow: auto;
    padding: var(--s4);
    border-radius: var(--radius-lg);
    background: var(--surface-1);
    border: 1px solid var(--border-strong);
    box-shadow: 0 24px 48px rgba(0, 0, 0, 0.45);
  }
  h2 {
    font-size: 15px;
    font-weight: 600;
    line-height: 1.4;
  }
  .body {
    margin-top: var(--s2);
    color: var(--text-2);
    user-select: text;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--s2);
    margin-top: var(--s4);
  }
</style>

<script lang="ts" generics="T extends string">
  // One choice in the Play bar: shows what is chosen, opens a small list above itself.
  import Check from "@lucide/svelte/icons/check";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import { fly, fade } from "svelte/transition";
  import { fadeQuick, rise } from "../lib/motion";

  let {
    label,
    options,
    value,
    onchange,
    disabled = false,
  }: { label: string; options: { value: T; label: string; hint?: string }[]; value: T; onchange: (v: T) => void; disabled?: boolean } = $props();

  let open = $state(false);
  let root: HTMLDivElement | undefined = $state();
  const chosen = $derived(options.find((o) => o.value === value));

  function pick(v: T) {
    open = false;
    if (v !== value) onchange(v);
  }

  function onkeydown(e: KeyboardEvent) {
    if (!open) return;
    if (e.key === "Escape") {
      open = false;
      root?.querySelector("button")?.focus();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const all = [...(root?.querySelectorAll<HTMLButtonElement>(".option") ?? [])];
      const at = all.indexOf(document.activeElement as HTMLButtonElement);
      all[(at + (e.key === "ArrowDown" ? 1 : -1) + all.length) % all.length]?.focus();
    }
  }
</script>

<svelte:window onpointerdown={(e) => open && !root?.contains(e.target as Node) && (open = false)} {onkeydown} />

<div class="picker" bind:this={root}>
  <button class="now" class:open {disabled} onclick={() => (open = !open)} aria-haspopup="listbox" aria-expanded={open}>
    <span class="what">{label}</span>
    <span class="value">{chosen?.label ?? value}<ChevronUp size={14} strokeWidth={2} /></span>
  </button>
  {#if open}
    <div class="list" role="listbox" aria-label={label} in:fly={rise(150)} out:fade={fadeQuick(90)}>
      {#each options as o (o.value)}
        <button class="option" role="option" aria-selected={o.value === value} onclick={() => pick(o.value)}>
          <span class="text">
            <span class="name">{o.label}</span>
            {#if o.hint}<span class="hint">{o.hint}</span>{/if}
          </span>
          {#if o.value === value}<Check size={16} strokeWidth={2.25} />{/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .picker {
    position: relative;
  }
  .now {
    height: 52px;
    min-width: 104px;
    padding: 0 14px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    align-items: flex-start;
    gap: 1px;
    border: 0;
    border-radius: 10px;
    background: transparent;
    text-align: left;
    transition: background var(--fast) var(--ease);
  }
  .now:hover:not(:disabled),
  .now.open {
    background: rgba(255, 255, 255, 0.09);
  }
  .now:disabled {
    opacity: 0.55;
  }
  .what {
    font-size: 11px;
    color: var(--text-2);
    line-height: 1.3;
  }
  .value {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 15px;
    font-weight: 600;
    line-height: 1.3;
  }
  .value :global(svg) {
    color: var(--text-2);
    transition: transform var(--mid) var(--ease);
  }
  .now.open .value :global(svg) {
    transform: rotate(180deg);
  }
  .list {
    position: absolute;
    left: 0;
    bottom: calc(100% + 18px);
    width: 268px;
    padding: 6px;
    border-radius: var(--radius-lg);
    background: var(--surface-3);
    border: 1px solid var(--border-strong);
    box-shadow: 0 18px 44px rgba(4, 2, 12, 0.6);
    z-index: 20;
  }
  .option {
    width: 100%;
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding: 9px 10px;
    border: 0;
    border-radius: 9px;
    background: transparent;
    text-align: left;
    transition: background var(--fast) var(--ease);
  }
  .option:hover,
  .option:focus-visible {
    background: rgba(255, 255, 255, 0.08);
  }
  .text {
    flex: 1;
    display: flex;
    flex-direction: column;
  }
  .name {
    font-weight: 600;
  }
  .hint {
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-2);
  }
</style>

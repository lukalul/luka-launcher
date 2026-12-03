<script lang="ts">
  // The menu above the sidebar's account card: switch with one click, add an offline account by typing a name and
  // pressing Enter, sign in with Microsoft, or open the Accounts screen.
  import Check from "@lucide/svelte/icons/check";
  import LogIn from "@lucide/svelte/icons/log-in";
  import Users from "@lucide/svelte/icons/users";
  import { fly, fade } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import type { Account } from "../lib/api";
  import { app } from "../lib/state.svelte";
  import { reduced } from "../lib/motion";
  import Avatar from "./Avatar.svelte";
  import OfflineNameField from "./OfflineNameField.svelte";

  let { anchor }: { anchor: HTMLElement | undefined } = $props();
  let menu: HTMLDivElement | undefined = $state();
  const d = (ms: number) => (reduced() ? 0 : ms);

  function pick(a: Account) {
    app.selectAccount(a);
    app.switcherOpen = false;
  }

  function onpointerdown(e: PointerEvent) {
    const t = e.target as Node;
    if (menu?.contains(t) || anchor?.contains(t)) return;
    app.switcherOpen = false;
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      app.switcherOpen = false;
      anchor?.focus();
    }
  }
</script>

<svelte:window {onpointerdown} {onkeydown} />

<div class="menu" bind:this={menu} role="dialog" aria-label="Switch account" in:fly={{ y: 4, duration: d(160), easing: cubicOut }} out:fade={{ duration: d(100) }}>
  {#if app.accounts.length}
    <div class="list">
      {#each app.accounts as a (a.kind + a.uuid)}
        <button class="row" class:active={a.selected} disabled={app.busy && !a.selected} onclick={() => pick(a)} aria-pressed={a.selected}>
          <Avatar seed={a.uuid} size={24} microsoft={a.kind === "msa"} />
          <span class="who">
            <span class="name">{a.name}</span>
            <span class="kind">{a.kind === "msa" ? "Microsoft" : "Offline"}</span>
          </span>
          {#if a.selected}<Check size={14} strokeWidth={2.25} class="tick" />{/if}
        </button>
      {/each}
    </div>
    <div class="sep"></div>
  {/if}
  <div class="add">
    <OfflineNameField compact autofocus onadded={() => (app.switcherOpen = false)} />
  </div>
  <div class="sep"></div>
  <button class="row item" disabled={app.busy} onclick={() => app.signInMicrosoft()}><LogIn size={16} strokeWidth={1.75} />Sign in with Microsoft</button>
  <button class="row item" onclick={() => app.go("accounts")}><Users size={16} strokeWidth={1.75} />Manage accounts</button>
</div>

<style>
  .menu {
    position: absolute;
    left: 0;
    bottom: calc(100% + var(--s2));
    width: 248px;
    padding: 6px;
    border-radius: var(--radius-lg);
    background: var(--surface-3);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 1px 2px rgba(0, 0, 0, 0.3),
      0 16px 40px rgba(0, 0, 0, 0.45);
    z-index: 30;
  }
  .list {
    max-height: 216px;
    overflow: auto;
  }
  .row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 40px;
    padding: 0 var(--s2);
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    text-align: left;
    transition: background var(--fast) var(--ease);
  }
  .row:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.05);
  }
  .row:disabled {
    opacity: 0.5;
  }
  .row.active {
    cursor: default;
  }
  .who {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    line-height: 1.25;
  }
  .name {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .kind {
    font-size: 11px;
    color: var(--text-3);
  }
  .row :global(.tick) {
    flex-shrink: 0;
    color: var(--lavender);
  }
  .item {
    height: 32px;
    color: var(--text-2);
    font-weight: 500;
  }
  .item:hover:not(:disabled) {
    color: var(--text);
  }
  .item :global(svg) {
    flex-shrink: 0;
    margin: 0 4px; /* 24 px wide like the heads above, so the labels line up */
  }
  .sep {
    height: 1px;
    margin: 6px -6px;
    background: var(--border-strong);
  }
  .add {
    padding: 2px;
  }
</style>

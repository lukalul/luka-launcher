<script lang="ts">
  // Left navigation. One accent marker slides to the active item; the account card at the bottom opens the account
  // menu (switch, add an offline name, sign in, manage).
  import Play from "@lucide/svelte/icons/play";
  import Newspaper from "@lucide/svelte/icons/newspaper";
  import Settings from "@lucide/svelte/icons/settings";
  import Users from "@lucide/svelte/icons/users";
  import ChevronsUpDown from "@lucide/svelte/icons/chevrons-up-down";
  import { app, type Page } from "../lib/state.svelte";
  import Avatar from "./Avatar.svelte";
  import AccountSwitcher from "./AccountSwitcher.svelte";

  const items: { id: Page; label: string; icon: typeof Play }[] = [
    { id: "home", label: "Play", icon: Play },
    { id: "news", label: "What's new", icon: Newspaper },
    { id: "settings", label: "Settings", icon: Settings },
    { id: "accounts", label: "Accounts", icon: Users },
  ];
  const index = $derived(items.findIndex((i) => i.id === app.page));
  let card: HTMLButtonElement | undefined = $state();
</script>

<nav class="side">
  <div class="items">
    <span class="marker" style:transform={`translateY(${index * 40}px)`}></span>
    {#each items as item (item.id)}
      <button class="item" class:active={app.page === item.id} onclick={() => app.go(item.id)} aria-current={app.page === item.id ? "page" : undefined}>
        <item.icon size={16} strokeWidth={1.75} />
        <span>{item.label}</span>
        {#if item.id === "news" && app.unseenNews}
          <span class="dot" title="New release notes"></span>
        {/if}
      </button>
    {/each}
  </div>

  <div class="me">
    {#if app.switcherOpen}
      <AccountSwitcher anchor={card} />
    {/if}
    <button
      class="account"
      class:open={app.switcherOpen}
      bind:this={card}
      onclick={() => (app.switcherOpen = !app.switcherOpen)}
      aria-haspopup="dialog"
      aria-expanded={app.switcherOpen}
    >
      {#if app.selected}
        <Avatar seed={app.selected.uuid} microsoft={app.selected.kind === "msa"} />
        <span class="who">
          <span class="name">{app.selected.name}</span>
          <span class="kind">{app.selected.kind === "msa" ? "Microsoft account" : "Offline account"}</span>
        </span>
      {:else}
        <span class="who"><span class="name">No account</span><span class="kind">Add one to play</span></span>
      {/if}
      <ChevronsUpDown size={14} strokeWidth={1.75} class="chev" />
    </button>
  </div>
</nav>

<style>
  .side {
    width: var(--sidebar);
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: var(--s3) var(--s2);
    background: var(--bg-sunken);
    border-right: 1px solid var(--border);
  }
  .items {
    position: relative;
    display: flex;
    flex-direction: column;
  }
  .marker {
    position: absolute;
    left: 0;
    top: 10px;
    width: 2px;
    height: 20px;
    border-radius: 2px;
    background: var(--accent);
    z-index: 1;
    transition: transform var(--slow) var(--ease);
  }
  .item {
    position: relative;
    height: 40px;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 0 var(--s3);
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--text-2);
    font-size: 13px;
    font-weight: 500;
    text-align: left;
    transition:
      background var(--fast) var(--ease),
      color var(--fast) var(--ease);
  }
  .item:hover {
    color: var(--text);
    background: var(--surface-1);
  }
  .item.active {
    color: var(--text);
    background: var(--surface-2);
  }
  .item.active :global(svg) {
    color: var(--lavender);
  }
  .dot {
    width: 6px;
    height: 6px;
    margin-left: auto;
    border-radius: 50%;
    background: var(--accent);
  }
  .account {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: var(--s2);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface-1);
    text-align: left;
    transition:
      background var(--fast) var(--ease),
      border-color var(--fast) var(--ease);
  }
  .me {
    position: relative;
  }
  .account:hover,
  .account.open {
    background: var(--surface-2);
    border-color: var(--border-strong);
  }
  .who {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
    line-height: 1.3;
  }
  .name {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .kind {
    font-size: 11px;
    color: var(--text-3);
  }
  .account :global(.chev) {
    color: var(--text-3);
    flex-shrink: 0;
  }
</style>

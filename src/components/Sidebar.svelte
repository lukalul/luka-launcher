<script lang="ts">
  // Left navigation, a slim rail over the picture: icon and name for every page. The head at the bottom opens the
  // account menu (switch, add an offline name, sign in, manage).
  import Play from "@lucide/svelte/icons/play";
  import Newspaper from "@lucide/svelte/icons/newspaper";
  import Settings from "@lucide/svelte/icons/settings";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import Clapperboard from "@lucide/svelte/icons/clapperboard";
  import { app, type Page } from "../lib/state.svelte";
  import Avatar from "./Avatar.svelte";
  import logo from "../assets/logo.png";
  import AccountSwitcher from "./AccountSwitcher.svelte";

  const items: { id: Page; label: string; icon: typeof Play }[] = [
    { id: "home", label: "Play", icon: Play },
    { id: "recordings", label: "Replays", icon: Clapperboard },
    { id: "news", label: "News", icon: Newspaper },
    { id: "settings", label: "Settings", icon: Settings },
  ];
  const index = $derived(items.findIndex((i) => i.id === app.page));
  let card: HTMLButtonElement | undefined = $state();
</script>

<nav class="side">
  <div class="brand" data-tauri-drag-region>
    <img src={logo} alt="luka" width="30" height="30" draggable="false" />
  </div>
  <div class="items">
    <span class="marker" class:none={index < 0} style:transform={`translateY(${Math.max(0, index) * 62}px)`}></span>
    {#each items as item (item.id)}
      <button class="item" class:active={app.page === item.id} onclick={() => app.go(item.id)} aria-current={app.page === item.id ? "page" : undefined}>
        <item.icon size={20} strokeWidth={1.75} />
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
      class:open={app.switcherOpen || app.page === "accounts"}
      bind:this={card}
      title={app.selected ? `${app.selected.name} (${app.selected.kind === "msa" ? "Microsoft account" : "offline account"})` : "Add an account"}
      onclick={() => (app.switcherOpen = !app.switcherOpen)}
      aria-haspopup="dialog"
      aria-expanded={app.switcherOpen}
    >
      {#if app.selected}
        <Avatar seed={app.selected.uuid} size={36} microsoft={app.selected.kind === "msa"} />
        <span class="name">{app.selected.name}</span>
      {:else}
        <UserPlus size={20} strokeWidth={1.75} />
        <span class="name">Account</span>
      {/if}
    </button>
  </div>
</nav>

<style>
  .side {
    width: var(--sidebar);
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    padding-bottom: 14px;
    background: rgba(8, 6, 16, 0.5);
    border-right: 1px solid rgba(255, 255, 255, 0.07);
    z-index: 2;
  }
  .brand {
    width: 100%;
    height: 68px;
    display: grid;
    place-items: center;
  }
  .brand img {
    pointer-events: none;
  }
  .items {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .marker {
    position: absolute;
    inset: 0 0 auto;
    height: 58px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.13);
    transition:
      transform var(--slow) var(--ease),
      opacity var(--mid) var(--ease);
  }
  .marker.none {
    opacity: 0;
  }
  .item {
    position: relative;
    width: 64px;
    height: 58px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 5px;
    border: 0;
    border-radius: 12px;
    background: transparent;
    color: rgba(255, 255, 255, 0.66);
    font-size: 11px;
    font-weight: 500;
    line-height: 1;
    transition:
      background var(--fast) var(--ease),
      color var(--fast) var(--ease);
  }
  .item:hover {
    color: #fff;
    background: rgba(255, 255, 255, 0.06);
  }
  .item.active {
    color: #fff;
    background: transparent;
  }
  .dot {
    position: absolute;
    top: 9px;
    right: 17px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 0 2px #14101f;
  }
  .me {
    position: relative;
    margin-top: auto;
  }
  .account {
    width: 68px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 8px 4px 7px;
    border: 0;
    border-radius: 12px;
    background: transparent;
    color: rgba(255, 255, 255, 0.8);
    transition: background var(--fast) var(--ease);
  }
  .account:hover,
  .account.open {
    background: rgba(255, 255, 255, 0.1);
  }
  .name {
    max-width: 100%;
    font-size: 11px;
    font-weight: 500;
    line-height: 1.2;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>

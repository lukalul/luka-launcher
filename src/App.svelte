<script lang="ts">
  import { onMount } from "svelte";
  import { fly } from "svelte/transition";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { inTauri } from "./lib/api";
  import { app } from "./lib/state.svelte";
  import { rise } from "./lib/motion";
  import TitleBar from "./components/TitleBar.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import Dialogs from "./components/Dialogs.svelte";
  import Toaster from "./components/Toaster.svelte";
  import Home from "./screens/Home.svelte";
  import WhatsNew from "./screens/WhatsNew.svelte";
  import Settings from "./screens/Settings.svelte";
  import Accounts from "./screens/Accounts.svelte";

  onMount(async () => {
    await app.start();
    // the window stays hidden until the first paint, so it never flashes white or half-built
    if (inTauri) requestAnimationFrame(() => getCurrentWindow().show());
  });
</script>

<div class="window">
  <TitleBar />
  <div class="body">
    <Sidebar />
    <main>
      {#key app.page}
        <div class="screen" in:fly={rise(220)}>
          {#if app.page === "home"}
            <Home />
          {:else if app.page === "news"}
            <WhatsNew />
          {:else if app.page === "settings"}
            <Settings />
          {:else}
            <Accounts />
          {/if}
        </div>
      {/key}
    </main>
  </div>
</div>

<Dialogs />

<Toaster />

<style>
  .window {
    height: 100%;
    display: flex;
    flex-direction: column;
    border: 1px solid var(--border);
  }
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  main {
    flex: 1;
    min-width: 0;
    position: relative;
    overflow: hidden;
  }
  .screen {
    position: absolute;
    inset: 0;
  }
</style>

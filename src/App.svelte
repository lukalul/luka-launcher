<script lang="ts">
  import { onMount } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { inTauri } from "./lib/api";
  import { app } from "./lib/state.svelte";
  import { fadeQuick, rise } from "./lib/motion";
  import { sceneOf, soft } from "./lib/scene";
  import TitleBar from "./components/TitleBar.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import Dialogs from "./components/Dialogs.svelte";
  import Toaster from "./components/Toaster.svelte";
  import Home from "./screens/Home.svelte";
  import Recordings from "./screens/Recordings.svelte";
  import WhatsNew from "./screens/WhatsNew.svelte";
  import Settings from "./screens/Settings.svelte";
  import Accounts from "./screens/Accounts.svelte";

  const scene = $derived(sceneOf(app.settings?.version));

  onMount(async () => {
    await app.start();
    // the window stays hidden until the first paint, so it never flashes white or half-built
    if (inTauri) requestAnimationFrame(() => getCurrentWindow().show());
  });
</script>

<div class="window">
  <!-- the picture lies under everything: sharp on Play, soft and dark behind the other pages -->
  <div class="back" aria-hidden="true">
    <div class="pic" style:background-image={`url(${soft})`}></div>
    {#if app.page === "home"}
      {#key scene}
        <div class="pic" style:background-image={`url(${scene})`} transition:fade={fadeQuick(260)}></div>
      {/key}
    {/if}
    <div class="shade" class:deep={app.page !== "home"}></div>
  </div>
  <Sidebar />
  <div class="body">
    <TitleBar />
    <main>
      {#key app.page}
        <div class="screen" in:fly={rise(220)}>
          {#if app.page === "home"}
            <Home />
          {:else if app.page === "recordings"}
            <Recordings />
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
    position: relative;
    height: 100%;
    display: flex;
    isolation: isolate;
  }
  .window::after {
    content: "";
    position: absolute;
    inset: 0;
    border: 1px solid rgba(255, 255, 255, 0.09);
    pointer-events: none;
    z-index: 5;
  }
  .back,
  .pic,
  .shade {
    position: absolute;
    inset: 0;
  }
  .back {
    z-index: -1;
    overflow: hidden;
    background: var(--bg);
  }
  .pic {
    background-size: cover;
    background-position: 50% 60%;
  }
  .shade {
    background: linear-gradient(90deg, rgba(8, 6, 18, 0.62), rgba(8, 6, 18, 0.12) 55%, transparent), linear-gradient(0deg, rgba(8, 6, 18, 0.72), transparent 55%);
    transition: background-color var(--slow) var(--ease);
  }
  .shade.deep {
    background-color: rgba(9, 7, 18, 0.8);
  }
  .body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  main {
    flex: 1;
    min-height: 0;
    position: relative;
    overflow: hidden;
  }
  .screen {
    position: absolute;
    inset: 0;
  }
</style>

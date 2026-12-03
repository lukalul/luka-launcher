<script lang="ts">
  // The window's own title bar: the whole bar drags the window; minimize and close sit on the right like Windows' own.
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Minus from "@lucide/svelte/icons/minus";
  import X from "@lucide/svelte/icons/x";
  import { inTauri } from "../lib/api";
  import logo from "../assets/logo.png";

  const win = inTauri ? getCurrentWindow() : null;
</script>

<header class="bar" data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region>
    <img src={logo} alt="" width="18" height="18" draggable="false" />
    <span data-tauri-drag-region>luka</span>
  </div>
  <div class="controls">
    <button class="ctl" aria-label="Minimize" onclick={() => win?.minimize()}>
      <Minus size={16} strokeWidth={1.5} />
    </button>
    <button class="ctl close" aria-label="Close" onclick={() => win?.close()}>
      <X size={16} strokeWidth={1.5} />
    </button>
  </div>
</header>

<style>
  .bar {
    height: var(--titlebar);
    display: flex;
    align-items: center;
    justify-content: space-between;
    background: var(--bg-sunken);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding-left: var(--s3);
    font-size: 13px;
    font-weight: 600;
    letter-spacing: 0.01em;
    color: var(--text);
  }
  .brand img {
    pointer-events: none;
  }
  .controls {
    display: flex;
    height: 100%;
  }
  .ctl {
    width: 46px;
    height: 100%;
    display: grid;
    place-items: center;
    border: 0;
    background: transparent;
    color: var(--text-2);
    transition:
      background var(--fast) var(--ease),
      color var(--fast) var(--ease);
  }
  .ctl:hover {
    background: var(--surface-2);
    color: var(--text);
  }
  .ctl.close:hover {
    background: #c42b1c;
    color: #fff;
  }
  .ctl:focus-visible {
    outline-offset: -2px;
  }
</style>

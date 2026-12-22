<script lang="ts">
  // The window's own title bar, clear over the picture: the whole bar drags the window; minimize and close sit on the
  // right like Windows' own.
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Minus from "@lucide/svelte/icons/minus";
  import X from "@lucide/svelte/icons/x";
  import { inTauri } from "../lib/api";

  const win = inTauri ? getCurrentWindow() : null;
</script>

<header class="bar" data-tauri-drag-region>
  <button class="ctl" aria-label="Minimize" onclick={() => win?.minimize()}>
    <Minus size={16} strokeWidth={1.5} />
  </button>
  <button class="ctl close" aria-label="Close" onclick={() => win?.close()}>
    <X size={16} strokeWidth={1.5} />
  </button>
</header>

<style>
  .bar {
    height: var(--titlebar);
    display: flex;
    justify-content: flex-end;
    flex-shrink: 0;
  }
  .ctl {
    width: 46px;
    height: 100%;
    display: grid;
    place-items: center;
    border: 0;
    background: transparent;
    color: rgba(255, 255, 255, 0.75);
    transition:
      background var(--fast) var(--ease),
      color var(--fast) var(--ease);
  }
  .ctl:hover {
    background: rgba(255, 255, 255, 0.1);
    color: #fff;
  }
  .ctl.close:hover {
    background: #c42b1c;
  }
  .ctl:focus-visible {
    outline-offset: -2px;
  }
</style>

<script lang="ts">
  // The window's bar: project, undo and redo, what is being encoded, export, and the window buttons.
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Undo from "@lucide/svelte/icons/undo-2";
  import Redo from "@lucide/svelte/icons/redo-2";
  import Minus from "@lucide/svelte/icons/minus";
  import Square from "@lucide/svelte/icons/square";
  import X from "@lucide/svelte/icons/x";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import Layers from "@lucide/svelte/icons/layers";
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import Keyboard from "@lucide/svelte/icons/keyboard";
  import logo from "../../assets/logo.png";
  import { call, inTauri } from "../lib/bridge";
  import { ed } from "../lib/store.svelte";
  import { player } from "../lib/player";

  const win = inTauri ? getCurrentWindow() : null;
  let open = $state(false);
  const busy = $derived(ed.jobs.filter((j) => j.state === "running" || j.state === "waiting"));
  const running = $derived(busy.find((j) => j.state === "running"));
  const exporting = $derived(ed.exporting?.state === "running" ? ed.exporting : null);

  async function home() {
    ed.playing = false;
    if (ed.project.events.length) ed.project = { ...ed.project, cover: player.snapshot() };
    await ed.save();
    ed.screen = "start";
  }
  async function close() {
    if (ed.screen === "edit") await ed.save();
    void win?.close();
  }
</script>

<header data-tauri-drag-region>
  <div class="side" data-tauri-drag-region>
    {#if ed.screen === "edit"}
      <button class="b" title="All projects" onclick={home}><ArrowLeft size={16} /></button>
      <b class="name" data-tauri-drag-region>{ed.file}</b>
      <span class="state">{ed.saved ? "Saved" : "Saving…"}</span>
      <i></i>
      <button class="b" title="Undo (Ctrl+Z)" disabled={!ed.canUndo} onclick={() => ed.undo()}><Undo size={15} /></button>
      <button class="b" title="Redo (Ctrl+Y)" disabled={!ed.canRedo} onclick={() => ed.redo()}><Redo size={15} /></button>
    {:else}
      <img src={logo} alt="" width="18" height="18" draggable="false" /><b class="name" data-tauri-drag-region>luka editor</b>
    {/if}
  </div>
  <div class="side right" data-tauri-drag-region>
    {#if ed.jobs.length}
      <div class="queue">
        <button class="pill" class:on={open} onclick={() => (open = !open)}>
          {#if running}<svg viewBox="0 0 20 20" width="15" height="15"><circle cx="10" cy="10" r="8" /><circle cx="10" cy="10" r="8" class="arc" style:stroke-dashoffset={50.3 * (1 - running.progress)} /></svg>{:else}<Layers size={14} />{/if}
          {ed.paused && busy.length ? "Paused" : busy.length ? `Getting ${busy.length} ready` : "Clips ready"}
        </button>
        {#if open}
          <button class="away" aria-label="Close" onclick={() => (open = false)}></button>
          <div class="list">
            <div class="lhead"><b>Getting clips ready</b>
              <button title={ed.paused ? "Go on" : "Pause after this one"} onclick={() => call("jobs_pause", { on: !ed.paused })}>{#if ed.paused}<Play size={13} />{:else}<Pause size={13} />{/if}</button>
              <button onclick={() => call("jobs_clear")}>Clear finished</button></div>
            {#each [...ed.jobs].reverse() as j (j.id)}
              <div class="job"><div><b>{j.title}</b><span class:bad={j.state === "error"}>{j.state === "running" ? (j.message || `${Math.floor(j.progress * 100)}%${j.secondsLeft ? `, about ${Math.ceil(j.secondsLeft)} s left` : ""}`) : j.state === "waiting" ? "Waiting" : j.state === "done" ? "Done" : j.state === "stopped" ? "Stopped" : j.message}</span></div>
                {#if j.state === "running" || j.state === "waiting"}<button title="Stop" onclick={() => call("job_stop", { id: j.id })}><X size={13} /></button>{/if}
                {#if j.state === "running"}<i style:width={`${j.progress * 100}%`}></i>{/if}</div>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
    {#if ed.screen === "edit"}
      <button class="b" title="Shortcuts (?)" onclick={() => (ed.dialog = "keys")}><Keyboard size={16} /></button>
      <button class="btn primary export" onclick={() => (ed.dialog = "export")}>{#if exporting}<em style:width={`${exporting.progress * 100}%`}></em><span>Exporting {Math.floor(exporting.progress * 100)}%</span>{:else}Export{/if}</button>
    {/if}
    <div class="win">
      <button aria-label="Minimize" onclick={() => win?.minimize()}><Minus size={16} strokeWidth={1.5} /></button>
      <button aria-label="Maximize" onclick={() => win?.toggleMaximize()}><Square size={12} strokeWidth={1.5} /></button>
      <button class="close" aria-label="Close" onclick={close}><X size={16} strokeWidth={1.5} /></button>
    </div>
  </div>
</header>

<style>
  header { display: flex; justify-content: space-between; height: var(--titlebar); flex-shrink: 0; background: var(--surface-1); border-bottom: 1px solid var(--border); position: relative; z-index: 70; }
  .side { display: flex; align-items: center; gap: 4px; padding-left: 10px; min-width: 0; }
  .side.right { gap: 8px; padding: 0; }
  .side i { width: 1px; height: 16px; margin: 0 8px; background: var(--border-strong); }
  img { margin-right: 4px; pointer-events: none; }
  .name { max-width: 30vw; font-size: 13px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .state { margin-left: 6px; font-size: 11.5px; color: var(--text-3); }
  .b { display: grid; place-items: center; width: 28px; height: 28px; border: 0; border-radius: 6px; background: none; color: var(--text-2); }
  .b:hover:not(:disabled) { background: var(--surface-3); color: var(--text); }
  .b:disabled { opacity: 0.3; }
  .export { position: relative; height: 28px; overflow: hidden; padding: 0 16px; }
  .export em { position: absolute; left: 0; top: 0; bottom: 0; background: rgba(255, 255, 255, 0.28); }
  .export span { position: relative; }
  .queue { position: relative; }
  .pill { display: inline-flex; align-items: center; gap: 7px; height: 28px; padding: 0 11px; border: 1px solid var(--border-strong); border-radius: 8px; background: var(--surface-2); color: var(--text-2); font-size: 12px; }
  .pill:hover, .pill.on { color: var(--text); background: var(--surface-3); }
  circle { fill: none; stroke: var(--border-strong); stroke-width: 3; }
  .arc { stroke: var(--accent); stroke-dasharray: 50.3; transform: rotate(-90deg); transform-origin: center; transition: stroke-dashoffset 0.3s linear; }
  .away { position: fixed; inset: 0; border: 0; background: none; cursor: default; }
  .list { position: absolute; top: 34px; right: 0; width: 330px; max-height: 380px; overflow: auto; padding: 8px; border: 1px solid var(--border-strong); border-radius: 10px; background: var(--surface-1); box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5); }
  .lhead { display: flex; align-items: center; gap: 6px; padding: 2px 6px 8px; }
  .lhead b { flex: 1; }
  .list button { height: 24px; padding: 0 7px; border: 0; border-radius: 6px; background: none; color: var(--text-2); font-size: 12px; }
  .list button:hover { background: var(--surface-3); color: var(--text); }
  .job { position: relative; display: flex; align-items: center; padding: 7px 8px; border-radius: 6px; background: var(--surface-2); margin-bottom: 4px; overflow: hidden; }
  .job div { flex: 1; min-width: 0; }
  .job b { display: block; font-size: 12px; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .job span { font-size: 11px; color: var(--text-3); }
  .job span.bad { color: var(--danger); }
  .job i { position: absolute; left: 0; bottom: 0; height: 2px; margin: 0; background: var(--accent); }
  .win { display: flex; height: 100%; }
  .win button { width: 44px; height: 100%; display: grid; place-items: center; border: 0; background: none; color: var(--text-2); }
  .win button:hover { background: var(--surface-2); color: var(--text); }
  .win .close:hover { background: #c42b1c; color: #fff; }
</style>

<script lang="ts">
  import { onMount } from "svelte";
  import { fly } from "svelte/transition";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { inTauri, listen } from "./lib/bridge";
  import { ed } from "./lib/store.svelte";
  import { player } from "./lib/player";
  import { FORMATS } from "./lib/formats";
  import Top from "./parts/Top.svelte";
  import Start from "./parts/Start.svelte";
  import Library from "./parts/Library.svelte";
  import Preview from "./parts/Preview.svelte";
  import Inspector from "./parts/Inspector.svelte";
  import Timeline from "./parts/Timeline.svelte";
  import Export from "./parts/Export.svelte";
  import Dialog from "./parts/Dialog.svelte";
  import Segmented from "../components/Segmented.svelte";

  let preview = $state<Preview>();
  let seen = $state(false);
  let bottom = $state(Math.min(420, Math.max(270, innerHeight * 0.38)));

  onMount(() => {
    void ed.try(() => ed.start());
    if (inTauri) {
      requestAnimationFrame(() => getCurrentWindow().show());
      listen<{ paths: string[]; position: { x: number; y: number } }>("tauri://drag-drop", (e) => { if (ed.screen === "edit" && e.paths?.length) void ed.addFiles(e.paths); });
    }
  });

  const typing = (e: KeyboardEvent) => { const t = e.target as HTMLElement; return t.tagName === "TEXTAREA" || t.tagName === "SELECT" || (t.tagName === "INPUT" && !["range", "checkbox", "color"].includes((t as HTMLInputElement).type)); };
  let rate = 0;
  function step(frames: number) { ed.playing = false; ed.seek(ed.time + frames / ed.project.fps); }

  function key(e: KeyboardEvent) {
    if (ed.screen !== "edit") return;
    if (e.key === "Escape") { if (ed.dialog) ed.dialog = ""; else if (ed.drag) ed.drag = null; else ed.selected = []; return; }
    if (typing(e) || ed.dialog) return;
    const k = e.key.toLowerCase(), ctrl = e.ctrlKey || e.metaKey;
    const run = (f: () => void) => { e.preventDefault(); f(); };
    if (ctrl) {
      if (k === "z") return run(() => (e.shiftKey ? ed.redo() : ed.undo()));
      if (k === "y") return run(() => ed.redo());
      if (k === "s") return run(() => void ed.save());
      if (k === "c") return run(() => ed.copy());
      if (k === "x") return run(() => { ed.copy(); ed.remove(); });
      if (k === "v") return run(() => (e.shiftKey ? ed.pasteLook() : ed.paste()));
      if (k === "d") return run(() => ed.selected.length && ed.duplicate());
      if (k === "a") return run(() => (ed.selected = ed.project.events.map((c) => c.id)));
      if (k === "e") return run(() => (ed.dialog = "export"));
      return;
    }
    switch (e.code) {
      case "Space": return run(() => { rate = 0; ed.playing = !ed.playing; });
      case "ArrowLeft": return run(() => step(e.shiftKey ? -10 : -1));
      case "ArrowRight": return run(() => step(e.shiftKey ? 10 : 1));
      case "ArrowUp": return run(() => preview?.jump(-1));
      case "ArrowDown": return run(() => preview?.jump(1));
      case "Home": return run(() => { ed.seek(0); player.jumped(); });
      case "End": return run(() => { ed.seek(ed.length); player.jumped(); });
      case "Delete": case "Backspace": return run(() => ed.remove(e.shiftKey || ed.ripple));
    }
    if (k === "s") ed.split();
    else if (k === "q") ed.trimHere("in");
    else if (k === "w") ed.trimHere("out");
    else if (k === "m") ed.addMarker();
    else if (k === "n") ed.snap = !ed.snap;
    else if (k === "r") ed.ripple = !ed.ripple;
    else if (k === "l") ed.edit((p) => (p.loop.on = !p.loop.on && p.loop.b > p.loop.a));
    else if (k === "i") ed.edit((p) => (p.loop = { a: ed.time, b: Math.max(p.loop.b, ed.time + 0.5), on: true }));
    else if (k === "o") ed.edit((p) => (p.loop = { a: Math.min(p.loop.a, Math.max(0, ed.time - 0.5)), b: ed.time, on: true }));
    else if (k === "u") ed.link(!ed.focus?.link);
    else if (k === "t") ed.addText();
    else if (k === "?") ed.dialog = "keys";
  }

  function resize(e: PointerEvent) {
    const from = bottom, y = e.clientY;
    const move = (m: PointerEvent) => (bottom = Math.min(innerHeight - 260, Math.max(170, from + y - m.clientY)));
    const up = () => { removeEventListener("pointermove", move); removeEventListener("pointerup", up); };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  }
  const KEYS = [["Space", "Play or pause"], ["S", "Split at the playhead"], ["Q / W", "Trim the start / end to the playhead"], ["Del", "Delete"], ["Shift+Del", "Delete and close the gap"], ["Left / Right", "One frame (Shift: ten)"], ["Up / Down", "Previous / next cut"], ["M", "Marker"], ["I / O", "Loop start / end"], ["T", "Add text"], ["N", "Snapping"], ["R", "Close gaps by itself"], ["U", "Unlink picture and sound"], ["Ctrl+Z / Y", "Undo / redo"], ["Ctrl+C / V / D", "Copy, paste, duplicate"], ["Ctrl+Shift+V", "Paste the look only"], ["Ctrl+E", "Export"], ["Wheel", "Zoom the timeline (Shift: move)"], ["Ctrl + edge", "Stretch a clip (speed)"], ["Alt + drag", "Without snapping"], ["Shift + drag", "Drag a copy"], ["Alt + click", "Only the picture or only the sound"]];
</script>

<svelte:window onkeydown={key} onbeforeunload={() => void ed.save()} />

<div class="editor">
  <Top />
  {#if ed.noVideo && !seen}
    <div class="codecs" role="alert">
      <p><b>The preview cannot play video on this system, so it can stay black.</b> A package with video decoders is missing. Debian, Ubuntu, Mint: <code>gstreamer1.0-libav gstreamer1.0-plugins-good gstreamer1.0-plugins-bad</code>. Arch: <code>gst-libav gst-plugins-good gst-plugins-bad</code>. Fedora: <code>gstreamer1-plugin-libav gstreamer1-plugins-good gstreamer1-plugins-bad-free</code>. Install them, then open the editor again. Exported videos are not affected.</p>
      <button class="btn" onclick={() => (seen = true)}>Close</button>
    </div>
  {/if}
  {#if ed.screen === "start"}
    <Start />
  {:else}
    {#key ed.file}
      <div class="top"><Library /><Preview bind:this={preview} /><Inspector /></div>
      <div class="split" role="separator" aria-orientation="horizontal" onpointerdown={resize}></div>
      <div class="bottom" style:height={`${bottom}px`}><Timeline /></div>
    {/key}
  {/if}
</div>

{#if ed.drag}<div class="ghost" style:left={`${ed.drag.x + 12}px`} style:top={`${ed.drag.y + 10}px`}>{ed.drag.label}</div>{/if}
{#if ed.dialog === "export"}<Export />{/if}
{#if ed.dialog === "keys"}
  <Dialog title="Shortcuts" width={620} close={() => (ed.dialog = "")}><div class="keys">{#each KEYS as [k, v] (k)}<div><kbd>{k}</kbd><span>{v}</span></div>{/each}</div></Dialog>
{/if}
{#if ed.dialog === "project"}
  <Dialog title="Size and frame rate" close={() => (ed.dialog = "")}>
    <div class="formats">{#each FORMATS as f (f.name)}<button class:on={ed.project.width === f.w && ed.project.height === f.h} onclick={() => ed.edit((p) => { p.width = f.w; p.height = f.h; })}><b>{f.name}</b><span>{f.w}×{f.h}, {f.hint}</span></button>{/each}</div>
    <p class="muted">Frames a second</p>
    <Segmented label="Frames a second" options={[30, 60, 120].map((v) => ({ value: String(v), label: String(v) }))} value={String(ed.project.fps)} onchange={(v) => ed.edit((p) => (p.fps = +v))} />
  </Dialog>
{/if}
{#if ed.toast}{#key ed.toast.id}<div class="toast" class:bad={ed.toast.bad} role="status" transition:fly={{ y: 12, duration: 180 }}>{ed.toast.text}</div>{/key}{/if}

<style>
  .editor { height: 100%; display: flex; flex-direction: column; background: var(--bg); }
  .top { flex: 1; min-height: 0; display: grid; grid-template-columns: 330px minmax(0, 1fr) 306px; }
  .codecs { display: flex; align-items: center; gap: 16px; flex-shrink: 0; padding: 10px 16px; border-bottom: 1px solid rgba(242, 169, 59, 0.35); background: rgba(242, 169, 59, 0.07); font-size: 12.5px; }
  .codecs p { flex: 1; color: var(--text-2); }
  .codecs b { color: var(--text); }
  .codecs code { color: var(--text); user-select: text; }
  .split { height: 5px; margin: -2px 0; z-index: 5; cursor: ns-resize; flex-shrink: 0; }
  .split:hover { background: var(--accent-line); }
  .bottom { flex-shrink: 0; min-height: 0; }
  .ghost { position: fixed; z-index: 95; max-width: 220px; padding: 5px 10px; border-radius: 6px; background: var(--accent); color: #fff; font-size: 12px; font-weight: 500; pointer-events: none; box-shadow: 0 8px 24px rgba(0, 0, 0, 0.5); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .toast { position: fixed; left: 50%; bottom: 24px; z-index: 99; max-width: 560px; padding: 10px 16px; translate: -50% 0; border: 1px solid var(--border-strong); border-radius: 8px; background: var(--surface-3); box-shadow: 0 12px 40px rgba(0, 0, 0, 0.5); }
  .toast.bad { border-color: rgba(240, 106, 106, 0.5); }
  .keys { display: grid; grid-template-columns: 1fr 1fr; gap: 6px 24px; }
  .keys div { display: flex; align-items: baseline; gap: 10px; font-size: 12.5px; }
  .keys span { color: var(--text-2); }
  kbd { flex-shrink: 0; min-width: 92px; font: inherit; font-size: 12px; font-weight: 600; }
  .formats { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; margin-bottom: 16px; }
  .formats button { padding: 10px 12px; border: 1px solid var(--border-strong); border-radius: 8px; background: var(--surface-2); text-align: left; }
  .formats button.on { border-color: var(--accent); background: var(--accent-soft); }
  .formats b { display: block; }
  .formats span { font-size: 11.5px; color: var(--text-2); }
  .muted { margin-bottom: 8px; font-size: 12.5px; }
  :global(.editor input[type="range"]) { appearance: none; height: 16px; background: transparent; }
  :global(input[type="range"]::-webkit-slider-runnable-track) { height: 3px; border-radius: 3px; background: linear-gradient(to right, var(--accent) var(--p, 0%), var(--surface-3) var(--p, 0%)); }
  :global(.editor input[type="range"]::-webkit-slider-thumb) { appearance: none; width: 11px; height: 11px; margin-top: -4px; border-radius: 50%; background: #fff; }
  :global(input[type="checkbox"]) { accent-color: var(--accent); }
</style>

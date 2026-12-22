<script lang="ts">
  import { onMount } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import Folder from "@lucide/svelte/icons/folder-open";
  import Play from "@lucide/svelte/icons/play";
  import { ed } from "../lib/store.svelte";
  import { call, pick, reveal } from "../lib/bridge";
  import { choice, PRESETS, startExport } from "../lib/export.svelte";
  import { clock } from "../lib/timeline";
  import Dialog from "./Dialog.svelte";
  import Segmented from "../../components/Segmented.svelte";
  import Slider from "./Slider.svelte";

  let folder = $state(String(ed.hello?.settings.exportFolder ?? ed.hello?.exports ?? ""));
  let name = $state("");
  let more = $state(false);
  let starting = $state(false);
  const x = $derived(ed.exporting);
  const p = $derived(ed.project);
  const size = $derived.by(() => { const k = choice.height / Math.min(p.width, p.height); return `${Math.round((p.width * k) / 2) * 2}×${Math.round((p.height * k) / 2) * 2}`; });
  const length = $derived(choice.range && p.loop.b > p.loop.a ? p.loop.b - p.loop.a : ed.length);
  onMount(() => void call<string>("free_name", { folder, name: ed.file || "Video", ext: "mp4" }).then((n) => (name = n.replace(/^.*[\\/]/, "").replace(/\.mp4$/i, ""))).catch(() => (name = ed.file)));

  function take(id: string) {
    const q = PRESETS.find((y) => y.id === id)!;
    Object.assign(choice, { preset: id, height: q.height, fps: q.fps, quality: q.quality, maxMb: q.maxMb });
  }
  async function where() {
    const [f] = await pick("folder", "", folder);
    if (f) { folder = f; await call("settings_set", { key: "exportFolder", value: f }); }
  }
  async function go() {
    starting = true;
    await ed.try(() => startExport(`${folder}${ed.hello?.windows ? "\\" : "/"}${name.replace(/[<>:"/\\|?*]/g, "_") || "Video"}.mp4`));
    starting = false;
  }
  const stage = $derived(x?.stage === "recordings" ? x.message || (x.clips ? `Encoding recording ${x.clip} of ${x.clips}` : "Encoding the recordings") : x?.stage === "sound" ? "Mixing the sound" : x?.stage === "picture" ? `Putting the picture together${x.fps ? `, ${Math.round(x.fps)} frames a second` : ""}` : "Getting ready");
  const left = $derived(x?.secondsLeft ? `about ${x.secondsLeft > 90 ? `${Math.round(x.secondsLeft / 60)} min` : `${Math.ceil(x.secondsLeft)} s`} left` : "");
</script>

<Dialog title={x?.state === "running" ? "Exporting" : x?.state === "done" ? "Your video is ready" : "Export"} width={520} close={() => { ed.dialog = ""; if (x && x.state !== "running") ed.exporting = null; }}>
  {#if x?.state === "running"}
    <div class="big">{Math.floor(x.progress * 100)}%</div>
    <div class="bar"><i style:width={`${x.progress * 100}%`}></i></div>
    <p class="say">{stage}{left ? `, ${left}` : ""}</p>
    <p class="note">You can close this and keep editing. The export goes on in the background.</p>
    <div class="end"><button class="btn danger" onclick={() => call("export_stop")}>Stop</button><button class="btn" onclick={() => (ed.dialog = "")}>Keep editing</button></div>
  {:else if x?.state === "done"}
    <p class="ok"><Check size={18} /> {x.out?.replace(/^.*[\\/]/, "")}<span>{((x.bytes ?? 0) / 1e6).toFixed(1)} MB in {Math.round(x.seconds ?? 0)} s</span></p>
    <div class="end"><button class="btn" onclick={() => (ed.exporting = null)}>Export again</button><button class="btn" onclick={() => ed.try(() => reveal(x!.out!))}><Folder size={14} /> Show in folder</button><button class="btn primary" onclick={() => ed.try(() => reveal(x!.out!, true))}><Play size={14} /> Watch</button></div>
  {:else}
    {#if x?.state === "error"}<p class="bad">{x.message}</p>{/if}
    <div class="presets">
      {#each PRESETS as q (q.id)}<button class:on={choice.preset === q.id} onclick={() => take(q.id)}><b>{q.name}</b><span>{q.hint}</span></button>{/each}
    </div>
    <label class="line"><span>Name</span><input class="field" bind:value={name} /></label>
    <div class="line"><span>Folder</span><button class="path" title={folder} onclick={where}>{folder}</button></div>
    {#if p.loop.b > p.loop.a}<label class="line tick"><span>Only the loop</span><input type="checkbox" bind:checked={choice.range} /></label>{/if}
    <button class="link" onclick={() => (more = !more)}>{more ? "Fewer options" : "More options"}</button>
    {#if more}
      <div class="more">
        <div class="line"><span>Size</span><Segmented label="Size" options={[720, 1080, 1440, 2160].map((v) => ({ value: String(v), label: v === 2160 ? "4K" : `${v}p` }))} value={String(choice.height)} onchange={(v) => { choice.height = +v; choice.preset = ""; }} /></div>
        <div class="line"><span>Frames a second</span><Segmented label="Frames a second" options={[30, 60, 120].map((v) => ({ value: String(v), label: String(v) }))} value={String(choice.fps)} onchange={(v) => { choice.fps = +v; choice.preset = ""; }} /></div>
        <div class="line"><span>Format</span><Segmented label="Format" options={[{ value: "h264", label: "H.264" }, ...(ed.hello?.hevc ? [{ value: "hevc", label: "HEVC" }] : []), ...(ed.hello?.av1 ? [{ value: "av1", label: "AV1" }] : [])]} value={choice.codec} onchange={(v) => (choice.codec = v)} /></div>
        <div class="line" title="Recordings are drawn bigger and shrunk to the video's size"><span>Render scale</span><Segmented label="Render scale" options={[1, 2, 3, 4].map((v) => ({ value: String(v), label: `${v}x` }))} value={String(choice.scale)} onchange={(v) => (choice.scale = +v)} /></div>
        {#if choice.scale > 1}<p class="note">Smoother edges in recordings. The export takes longer.</p>{/if}
        <Slider label="Quality" value={40 - choice.quality} min={8} max={28} step={1} def={22} oninput={(v) => { choice.quality = 40 - v; choice.preset = ""; }} />
        <Slider label="Size limit" value={choice.maxMb} min={0} max={500} step={1} def={0} unit=" MB" oninput={(v) => { choice.maxMb = v; choice.preset = ""; }} />
      </div>
    {/if}
    <div class="end"><span class="sum">{clock(length)} at {size}, {choice.fps} fps{choice.maxMb ? `, up to ${Math.round(choice.maxMb)} MB` : ""}</span><button class="btn primary" disabled={!ed.length || starting} onclick={go}>{starting ? "Starting…" : "Export"}</button></div>
  {/if}
</Dialog>

<style>
  .presets { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; margin-bottom: 14px; }
  .presets button { padding: 10px 12px; border: 1px solid var(--border-strong); border-radius: 8px; background: var(--surface-2); text-align: left; }
  .presets button:hover { background: var(--surface-3); }
  .presets button.on { border-color: var(--accent); background: var(--accent-soft); }
  .presets b { display: block; font-size: 13px; }
  .presets span { font-size: 11.5px; color: var(--text-2); }
  .line { display: flex; align-items: center; gap: 12px; min-height: 40px; }
  .line > span { width: 110px; flex-shrink: 0; font-size: 12.5px; color: var(--text-2); }
  .line > :global(:last-child) { flex: 1; }
  .line.tick > :global(:last-child) { flex: none; }
  .path { height: 32px; min-width: 0; padding: 0 10px; border: 1px solid var(--border-strong); border-radius: 6px; background: var(--bg-sunken); text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .more { margin-top: 8px; padding-top: 6px; border-top: 1px solid var(--border); }
  .link { margin-top: 6px; font-size: 12px; }
  .end { display: flex; justify-content: flex-end; align-items: center; gap: 8px; margin-top: 18px; }
  .sum { flex: 1; font-size: 12px; color: var(--text-3); }
  .big { font-size: 40px; font-weight: 700; font-variant-numeric: tabular-nums; line-height: 1.2; }
  .bar { height: 6px; margin: 10px 0; border-radius: 6px; background: var(--surface-3); overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--accent); transition: width 0.3s linear; }
  .say { font-size: 13px; }
  .note { margin-top: 6px; font-size: 12px; color: var(--text-3); }
  .ok { display: flex; align-items: center; gap: 8px; font-weight: 600; }
  .ok :global(svg) { color: var(--ok); }
  .ok span { margin-left: auto; font-weight: 400; font-size: 12px; color: var(--text-3); }
  .bad { margin-bottom: 12px; padding: 9px 12px; border-radius: 7px; background: var(--danger-soft); color: #ffb0b0; font-size: 12.5px; user-select: text; }
</style>

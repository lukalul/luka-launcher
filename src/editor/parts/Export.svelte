<script lang="ts">
  import { onMount } from "svelte";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Check from "@lucide/svelte/icons/check";
  import Folder from "@lucide/svelte/icons/folder-open";
  import Play from "@lucide/svelte/icons/play";
  import { ed } from "../lib/store.svelte";
  import { call, pick, reveal } from "../lib/bridge";
  import { choice, DISCORD_FPS, fewer, FPS, MOST_FPS, PRESETS, rate, startExport, take, type Fewer } from "../lib/export.svelte";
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

  async function where() {
    const [f] = await pick("folder", "", folder);
    if (f) { folder = f; await call("settings_set", { key: "exportFolder", value: f }); }
  }
  function typed(e: Event & { currentTarget: HTMLInputElement }) {
    const v = Math.round(+e.currentTarget.value.replace(/[^\d.]/g, ""));
    if (v >= 1) rate(v);
    e.currentTarget.value = String(choice.fps);
  }
  let few = $state.raw<Fewer[]>([]);
  $effect(() => { const fps = choice.fps; void fewer(fps).then((v) => { if (fps === choice.fps) few = v; }); });
  const frames = $derived(Math.round(length * choice.fps));
  const n = (v: number) => Math.round(v).toLocaleString("en-US");
  // the recordings are drawn again at full quality: their game starts while the choices are made
  ed.warm(true);
  async function go() {
    starting = true;
    await ed.try(() => startExport(`${folder}${ed.hello?.windows ? "\\" : "/"}${name.replace(/[<>:"/\\|?*]/g, "_") || "Video"}.mp4`));
    starting = false;
  }
  const stage = $derived(x?.stage === "recordings" ? x.message || (x.clips ? `Drawing recording ${x.clip} of ${x.clips}` : "Drawing the recordings") : x?.stage === "sound" ? "Mixing the sound" : x?.stage === "picture" ? `Making the video${x.fps ? `, ${Math.round(x.fps)} frames a second` : ""}` : "Getting ready");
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
      {#each PRESETS as q (q.id)}{@const off = q.id === "discord" && choice.fps > DISCORD_FPS}<button class:on={choice.preset === q.id} disabled={off} onclick={() => take(q.id)}><b>{q.name}</b><span>{off ? `Takes up to ${DISCORD_FPS} FPS` : q.hint}</span></button>{/each}
    </div>
    <label class="line"><span>Name</span><input class="field" bind:value={name} /></label>
    <div class="line"><span>Folder</span><button class="path" title={folder} onclick={where}>{folder}</button></div>
    <div class="line"><span>Frames a second</span><div class="rates">{#each FPS as v (v)}<button class:on={choice.fps === v} onclick={() => rate(v)}>{v}</button>{/each}<input class="field" inputmode="numeric" aria-label="Any number of frames a second" title={`Any number from 1 to ${n(MOST_FPS)}`} value={choice.fps} onfocus={(e) => e.currentTarget.select()} onchange={typed} onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()} /></div></div>
    {#if few.length || frames > 30000}
      <div class="tell">
        {#each few.slice(0, 2) as f (f.name)}
          <p><b>{f.name}</b> {f.replay ? `was recorded at about ${n(f.own)} frames a second. Movement stays smooth above that, but your view only turns ${n(f.own)} times a second.` : `has ${n(f.own)} frames a second. Above that its pictures are shown more than once.`}</p>
        {/each}
        {#if few.length > 2}<p>{few.length - 2} more clips have fewer than {n(choice.fps)} frames a second too.</p>{/if}
        {#if frames > 30000}<p>This video gets {n(frames)} frames, so it takes long and the file is big.</p>{/if}
      </div>
    {/if}
    {#if p.loop.b > p.loop.a}<label class="line tick"><span>Only the loop</span><input class="switch" type="checkbox" bind:checked={choice.range} /></label>{/if}
    <button class="more" aria-expanded={more} onclick={() => (more = !more)}><ChevronDown size={13} />{more ? "Less" : "More"}</button>
    {#if more}
      <div class="rest">
        <div class="line"><span>Size</span><Segmented label="Size" options={[720, 1080, 1440, 2160].map((v) => ({ value: String(v), label: v === 2160 ? "4K" : `${v}p` }))} value={String(choice.height)} onchange={(v) => { choice.height = +v; choice.preset = ""; }} /></div>
        <div class="line"><span>Format</span><Segmented label="Format" options={[{ value: "h264", label: "H.264" }, ...(ed.hello?.hevc ? [{ value: "hevc", label: "HEVC" }] : []), ...(ed.hello?.av1 ? [{ value: "av1", label: "AV1" }] : [])]} value={choice.codec} onchange={(v) => (choice.codec = v)} /></div>
        <div class="line" title="Recordings are drawn bigger and shrunk to the video's size"><span>Smoother edges</span><Segmented label="Smoother edges" options={[1, 2, 3, 4].map((v) => ({ value: String(v), label: v === 1 ? "Off" : `${v}×` }))} value={String(choice.scale)} onchange={(v) => (choice.scale = +v)} /></div>
        {#if choice.scale > 1}<p class="note">Recordings are drawn {choice.scale} times as big and made smaller. The export takes longer.</p>{/if}
        <Slider label="Quality" value={40 - choice.quality} min={8} max={28} step={1} def={22} oninput={(v) => { choice.quality = 40 - v; choice.preset = ""; }} />
        <Slider label="Size limit" value={choice.maxMb} min={0} max={500} step={1} def={0} unit=" MB" oninput={(v) => { choice.maxMb = v; choice.preset = ""; }} />
      </div>
    {/if}
    <div class="end go"><span class="sum">{clock(length)} at {size}, {n(choice.fps)} fps{choice.maxMb ? `, up to ${Math.round(choice.maxMb)} MB` : ""}</span><button class="btn primary" disabled={!ed.length || starting} onclick={go}>{starting ? "Starting…" : "Export"}</button></div>
  {/if}
</Dialog>

<style>
  .presets { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; margin-bottom: 14px; }
  .presets button { padding: 8px 11px; border: 1px solid var(--border-strong); border-radius: 8px; background: var(--surface-2); text-align: left; }
  .presets button:disabled { opacity: 0.45; }
  .presets button:hover:not(:disabled) { background: var(--surface-3); }
  .presets button.on { border-color: var(--accent-line); background: var(--accent-soft); }
  .presets b { display: block; font-size: 13px; }
  .presets span { font-size: 11.5px; color: var(--text-2); }
  .line { display: flex; align-items: center; gap: 12px; min-height: 38px; }
  .line > span { width: 110px; flex-shrink: 0; font-size: 12.5px; color: var(--text-2); }
  .line > :global(:last-child) { flex: 1; }
  .line.tick > :global(:last-child) { flex: none; }
  .path { height: 30px; min-width: 0; padding: 0 10px; border: 1px solid var(--border-strong); border-radius: 8px; background: var(--bg-sunken); text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rest { margin-top: 6px; padding-top: 6px; border-top: 1px solid var(--border); }
  .rates { display: flex; gap: 5px; }
  .rates button { flex: 1; height: 30px; padding: 0; border: 1px solid var(--border-strong); border-radius: 8px; background: var(--surface-2); color: var(--text-2); font-size: 12.5px; font-variant-numeric: tabular-nums; }
  .rates button:hover { background: var(--surface-3); color: var(--text); }
  .rates button.on { border-color: var(--accent-line); background: var(--accent-soft); color: var(--text); }
  .rates .field { flex: 0 0 76px; width: 76px; text-align: right; font-variant-numeric: tabular-nums; }
  .tell { margin: 4px 0 6px; padding: 8px 11px; border-radius: 8px; background: var(--surface-2); font-size: 12px; color: var(--text-2); }
  .tell p + p { margin-top: 5px; }
  .tell b { color: var(--text); overflow-wrap: anywhere; }
  /* stays in sight while the rest scrolls */
  .go { position: sticky; bottom: -18px; margin-bottom: -18px; padding: 12px 0 18px; background: var(--surface-1); }
  .end { display: flex; justify-content: flex-end; align-items: center; gap: 8px; margin-top: 18px; }
  .sum { flex: 1; font-size: 12px; color: var(--text-3); }
  .big { font-size: 32px; font-weight: 600; font-variant-numeric: tabular-nums; line-height: 1.2; }
  .bar { height: 6px; margin: 10px 0; border-radius: 6px; background: var(--surface-3); overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--accent); transition: width 0.3s linear; }
  .say { font-size: 13px; }
  .note { margin-top: 6px; font-size: 12px; color: var(--text-3); }
  .ok { display: flex; align-items: center; gap: 8px; font-weight: 600; }
  .ok :global(svg) { color: var(--ok); }
  .ok span { margin-left: auto; font-weight: 400; font-size: 12px; color: var(--text-3); }
  .bad { margin-bottom: 12px; padding: 9px 12px; border-radius: 7px; background: var(--danger-soft); color: var(--danger); font-size: 12.5px; user-select: text; }
</style>

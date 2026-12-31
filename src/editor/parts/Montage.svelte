<script lang="ts">
  import Swords from "@lucide/svelte/icons/swords";
  import Music from "@lucide/svelte/icons/music";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import X from "@lucide/svelte/icons/x";
  import { ed } from "../lib/store.svelte";
  import { call, pick } from "../lib/bridge";
  import { montage, type MontageOptions } from "../lib/montage";
  import { clock } from "../lib/timeline";
  import type { Media } from "../lib/types";
  import Segmented from "../../components/Segmented.svelte";
  import Slider from "./Slider.svelte";
  import SyncHits from "./SyncHits.svelte";

  let chosen = $state<string[]>([]);
  let song = $state.raw<Media | null>(null);
  let busy = $state("");
  let more = $state(false);
  let o = $state<MontageOptions>({ style: "velocity", before: 2.2, after: 1.2, beats: 4, songFrom: 0, bestLast: true, title: "", gameSound: 0.5 });
  const list = $derived(ed.recordings.filter((r) => (r.info?.kills.length ?? 0) > 0));
  const kills = $derived(list.filter((r) => chosen.includes(r.path)).reduce((n, r) => n + r.info!.kills.length, 0));

  async function pickSong() {
    const [path] = await pick("open");
    if (!path) return;
    const [m] = await ed.addFiles([path]);
    if (m?.audio) song = m; else if (m) ed.say("That file has no sound", true);
  }

  async function make() {
    busy = "Reading the kills…";
    await ed.try(async () => {
      const media = (await ed.addFiles(list.filter((r) => chosen.includes(r.path)).sort((a, b) => a.modified - b.modified).map((r) => r.path))).filter((m) => m.kills.length);
      let beats: number[] = [];
      if (song) {
        busy = "Listening to the song…";
        beats = (await call<{ beats: number[] }>("beats", { path: song.path })).beats;
        if (!beats.length) throw "No steady beat was found in this song. Take another one, or make the montage without a song.";
      }
      let made = 0;
      ed.edit((p) => {
        const r = montage(p, media, $state.snapshot(o) as MontageOptions, song ? { media: song, beats } : undefined);
        made = r.made;
        p.events = r.clips;
        p.markers = r.beats.map((t) => ({ t, label: "beat" }));
      });
      ed.selected = [];
      ed.seek(0);
      ed.fit++;
      ed.say(`${made} clips from ${kills} kills. Undo brings the old timeline back`);
    });
    busy = "";
  }
</script>

{#if ed.project.events.length}
  <h4 class="first">Clips on the timeline</h4>
  <SyncHits />
  <h4>New montage</h4>
{/if}
<p class="lead">Pick recordings. luka finds your kills, cuts around them and, with a song, puts every kill on a beat.</p>
<div class="recs">
  {#each list as r (r.path)}
    <label><input type="checkbox" checked={chosen.includes(r.path)} onchange={() => (chosen = chosen.includes(r.path) ? chosen.filter((x) => x !== r.path) : [...chosen, r.path])} />
      <span>{r.name}</span><em><Swords size={10} /> {r.info!.kills.length}</em></label>
  {:else}<p class="none">None of your recordings has a kill in it yet.</p>{/each}
</div>
{#if list.length > 1}<button class="link" onclick={() => (chosen = chosen.length === list.length ? [] : list.map((r) => r.path))}>{chosen.length === list.length ? "None" : "All of them"}</button>{/if}

<h4>Song</h4>
{#if song}
  <div class="song"><Music size={14} /><span>{song.name}</span><button aria-label="Remove the song" onclick={() => (song = null)}><X size={13} /></button></div>
  <Slider label="Start at" value={o.songFrom} min={0} max={Math.max(1, song.duration - 5)} step={0.1} def={0} unit=" s" oninput={(v) => (o.songFrom = v)} />
  <Slider label="Beats a clip" value={o.beats} min={2} max={16} step={1} def={4} oninput={(v) => (o.beats = v)} />
{:else}
  <button class="btn wide" onclick={pickSong}><Music size={14} /> Choose a song</button>
{/if}
<h4>Style</h4>
<Segmented label="Style" options={[{ value: "clean", label: "Calm" }, { value: "velocity", label: "Slow-mo" }, { value: "hype", label: "Wild" }]} value={o.style} onchange={(v) => (o.style = v)} />
<button class="more" aria-expanded={more} onclick={() => (more = !more)}><ChevronDown size={13} />{more ? "Less" : "More"}</button>
{#if more}
  {#if !song}
  <Slider label="Before a kill" value={o.before} min={0.3} max={8} step={0.1} def={2.2} unit=" s" oninput={(v) => (o.before = v)} />
  <Slider label="After a kill" value={o.after} min={0.2} max={5} step={0.1} def={1.2} unit=" s" oninput={(v) => (o.after = v)} />
  {/if}
<Slider label="Game sound" value={o.gameSound} min={0} max={1} def={0.5} unit="%" mult={100} oninput={(v) => (o.gameSound = v)} />
<label class="tick">Best moments at the end <input class="switch" type="checkbox" bind:checked={o.bestLast} /></label>
<input class="field" placeholder="Title at the start (optional)" bind:value={o.title} />
{/if}
<div class="make"><button class="btn primary wide" disabled={!chosen.length || !!busy} onclick={make}>{busy || (chosen.length ? `Make it from ${kills} kill${kills === 1 ? "" : "s"}` : "Pick recordings first")}</button>
{#if ed.project.events.length}<p class="note">This replaces the {clock(ed.length)} timeline. Undo brings it back.</p>{/if}</div>

<style>
  .lead { margin-bottom: 10px; font-size: 12px; color: var(--text-2); }
  h4 { margin: 16px 0 8px; font-size: 12px; font-weight: 600; color: var(--text-2); }
  .first { margin-top: 0; }
  .recs { max-height: 210px; overflow-y: auto; border: 1px solid var(--border); border-radius: 8px; background: var(--surface-1); }
  .recs label { display: flex; align-items: center; gap: 8px; padding: 6px 8px; font-size: 12px; }
  .recs label:hover { background: var(--surface-2); }
  .recs span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  em { display: inline-flex; align-items: center; gap: 3px; font-style: normal; font-size: 11px; color: var(--danger); }
  .none { padding: 12px; font-size: 12px; color: var(--text-3); }
  .link { margin-top: 6px; font-size: 12px; }
  .wide { width: 100%; margin: 4px 0; }
  .make { position: sticky; bottom: -12px; margin: 12px -12px -12px; padding: 8px 12px 12px; background: var(--surface-1); border-top: 1px solid var(--border); }
  .song { display: flex; align-items: center; gap: 8px; height: 32px; padding: 0 6px 0 10px; border-radius: 6px; background: var(--surface-3); font-size: 12px; }
  .song span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .song button { display: grid; place-items: center; width: 22px; height: 22px; border: 0; background: none; color: var(--text-3); }
  .tick { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin: 8px 0 10px; font-size: 12px; color: var(--text-2); }
  .note { margin-top: 6px; font-size: 11px; color: var(--text-3); }
</style>

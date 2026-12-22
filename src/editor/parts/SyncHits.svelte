<script lang="ts">
  // Hits on the beat of the song, for clips that are already on the timeline.
  import Audio from "@lucide/svelte/icons/audio-lines";
  import { ed } from "../lib/store.svelte";
  import { memory } from "../lib/sync-choice.svelte";
  import Segmented from "../../components/Segmented.svelte";

  let busy = $state(false);
  const picked = $derived(ed.chosen.filter((c) => ed.trackOf(c)?.kind === "video" && ["replay", "video"].includes(ed.media.get(c.media ?? "")?.kind ?? "")).length);

  async function run() {
    busy = true;
    await ed.syncHits({ every: +memory.every, stretch: memory.change === "speed" });
    busy = false;
  }
</script>

<div class="choice"><span>Hits may land on every</span>
  <Segmented label="Hits may land on every" options={[{ value: "1", label: "Beat" }, { value: "2", label: "2nd" }, { value: "4", label: "4th" }]} value={memory.every} onchange={(v) => (memory.every = v)} /></div>
<div class="choice"><span>To get there</span>
  <Segmented label="To get there" options={[{ value: "move", label: "Move only" }, { value: "speed", label: "Stretch" }]} value={memory.change} onchange={(v) => (memory.change = v)} /></div>
<button class="btn wide" disabled={busy} onclick={run}><Audio size={14} /> {busy ? "Listening…" : "Sync hits to the beat"}</button>
<p class="note">{picked ? `For the ${picked === 1 ? "selected clip" : `${picked} selected clips`}.` : "For all your gameplay on the timeline."} {memory.change === "speed" ? "Clips play up to 12% faster or slower between hits, so more of them fit." : "One hit of every clip lands exactly, others when they fit."}</p>

<style>
  .choice { margin-bottom: 8px; }
  .choice span { display: block; margin-bottom: 4px; font-size: 12px; color: var(--text-2); }
  .choice :global(button) { white-space: nowrap; }
  .wide { width: 100%; }
  .note { margin-top: 6px; font-size: 11px; color: var(--text-3); }
</style>

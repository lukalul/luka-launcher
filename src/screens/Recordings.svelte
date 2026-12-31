<script lang="ts">
  // The player's recordings and clips of every installed version, newest first; one click opens one in the editor.
  import Clapperboard from "@lucide/svelte/icons/clapperboard";
  import Scissors from "@lucide/svelte/icons/scissors";
  import Search from "@lucide/svelte/icons/search";
  import { onMount } from "svelte";
  import { api, listen, message, type Recording } from "../lib/api";
  import { notify } from "../lib/notify.svelte";

  let all = $state<Recording[] | null>(null);
  let find = $state("");
  const list = $derived((all ?? []).filter((r) => r.name.toLowerCase().includes(find.trim().toLowerCase())));

  const load = () =>
    api
      .recordings()
      .then((r) => {
        // the page asks again whenever the window comes to the front: the same answer changes nothing
        if (!all || r.length !== all.length || r.some((x, i) => x.path !== all![i].path || x.modified !== all![i].modified || x.duration !== all![i].duration || x.picture !== all![i].picture)) all = r;
      })
      .catch((e) => {
        all = [];
        notify({ kind: "error", title: "Could not read your recordings", detail: message(e) });
      });
  onMount(() => {
    load();
    const off = listen("recordings-read", load);
    return () => void off.then((f) => f());
  });

  const open = (path: string | null) => api.openEditor(path).catch((e) => notify({ kind: "error", title: "Could not open the editor", detail: message(e) }));

  const length = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;
  const size = (b: number) => (b < 1e6 ? `${Math.max(1, Math.round(b / 1e3))} KB` : `${(b / 1e6).toFixed(b < 1e7 ? 1 : 0)} MB`);
  function when(ms: number) {
    const d = new Date(ms), days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(ms).setHours(0, 0, 0, 0)) / 864e5);
    const time = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    return days === 0 ? `Today ${time}` : days === 1 ? `Yesterday ${time}` : d.toLocaleDateString([], { day: "numeric", month: "short", year: d.getFullYear() === new Date().getFullYear() ? undefined : "numeric" });
  }
</script>

<svelte:window onfocus={load} />

<section class="page">
  <header>
    <div>
      <h1>Replays</h1>
      <p class="muted">Cut them, add music and effects, and make a video</p>
    </div>
    <div class="right">
      {#if all && all.length > 6}
        <label class="search"><Search size={14} strokeWidth={1.75} /><input class="field" placeholder="Search" bind:value={find} /></label>
      {/if}
      <button class="btn primary" onclick={() => open(null)}><Clapperboard size={16} strokeWidth={1.75} /> Open the editor</button>
    </div>
  </header>

  <div class="scroll">
    {#if all && all.length === 0}
      <div class="empty">
        <h2>No recordings yet</h2>
        <p>Press F6 in the game to start one and F7 to stop, or F9 to keep the last moments with Instant Replay.</p>
      </div>
    {:else if all && list.length === 0}
      <p class="muted none">Nothing is called "{find}"</p>
    {:else}
      <div class="grid">
        {#each list as r (r.path)}
          <button class="item" onclick={() => open(r.path)} title={`Open ${r.name} in the editor`}>
            <span class="picture">
              {#if r.picture}<img src={r.picture} alt="" draggable="false" />{:else}<Clapperboard size={26} strokeWidth={1.25} />{/if}
              {#if r.duration}<span class="length">{length(r.duration)}</span>{/if}
              <span class="cut"><Scissors size={14} strokeWidth={2} /> Edit</span>
            </span>
            <span class="name">{r.name}</span>
            <span class="info">{when(r.modified)} · {r.mc} · {size(r.bytes)}{r.kills ? ` · ${r.kills} kill${r.kills > 1 ? "s" : ""}` : ""}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>
</section>

<style>
  .page {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--s3);
    padding: 0 28px 20px 36px;
  }
  .right {
    display: flex;
    gap: var(--s2);
  }
  .search {
    position: relative;
  }
  .search :global(svg) {
    position: absolute;
    left: 10px;
    top: 9px;
    color: var(--text-3);
  }
  .search .field {
    width: 180px;
    padding-left: 30px;
  }
  .scroll {
    flex: 1;
    overflow: auto;
    padding: 0 22px 28px 36px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    gap: 20px 16px;
  }
  .item {
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    text-align: left;
    /* what is out of sight is not drawn, and its picture not unpacked */
    content-visibility: auto;
    contain-intrinsic-size: auto 170px;
    overflow-clip-margin: 6px;
  }
  .picture {
    position: relative;
    display: grid;
    place-items: center;
    aspect-ratio: 16 / 9;
    border-radius: 12px;
    overflow: hidden;
    background: rgba(255, 255, 255, 0.06);
    color: rgba(255, 255, 255, 0.35);
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.08);
  }
  .picture img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .length,
  .cut {
    position: absolute;
    bottom: 8px;
    padding: 2px 7px;
    border-radius: 6px;
    font-size: 12px;
    font-weight: 600;
    color: #fff;
  }
  .length {
    right: 8px;
    background: rgba(8, 6, 16, 0.75);
    font-variant-numeric: tabular-nums;
  }
  .cut {
    left: 8px;
    display: flex;
    align-items: center;
    gap: 5px;
    background: #fff;
    color: #14101f;
    opacity: 0;
    transition: opacity var(--fast) var(--ease);
  }
  .item:hover .cut,
  .item:focus-visible .cut {
    opacity: 1;
  }
  .name {
    margin-top: 8px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .info {
    font-size: 12px;
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .empty {
    max-width: 420px;
    padding-top: 12px;
  }
  .empty h2 {
    font-size: 15px;
    font-weight: 600;
  }
  .empty p {
    margin-top: 6px;
    color: var(--text-2);
  }
  .none {
    padding-top: 12px;
  }
</style>

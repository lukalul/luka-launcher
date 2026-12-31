<script lang="ts">
  // The left side: recordings and files, text, effects, transitions, and the montage maker.
  import Film from "@lucide/svelte/icons/film";
  import Type from "@lucide/svelte/icons/type";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Blend from "@lucide/svelte/icons/blend";
  import Swords from "@lucide/svelte/icons/swords";
  import Music from "@lucide/svelte/icons/music";
  import Picture from "@lucide/svelte/icons/image";
  import Plus from "@lucide/svelte/icons/plus";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Search from "@lucide/svelte/icons/search";
  import { ed, type Recording, type Strip } from "../lib/store.svelte";
  import { pick } from "../lib/bridge";
  import { clock } from "../lib/timeline";
  import { FX, LOOKS, TRANSITIONS } from "../lib/fx";
  import { TEXT, type Clip, type Media } from "../lib/types";
  import Montage from "./Montage.svelte";

  const tabs = [
    { id: "media", label: "Clips", icon: Film },
    { id: "text", label: "Text", icon: Type },
    { id: "effects", label: "Effects", icon: Sparkles },
    { id: "transitions", label: "Transitions", icon: Blend },
    { id: "montage", label: "Montage", icon: Swords },
  ] as const;

  let query = $state("");
  let onlyKills = $state(false);
  let more = $state(false);
  const recordings = $derived(ed.recordings.filter((r) => (!query || r.name.toLowerCase().includes(query.toLowerCase())) && (!onlyKills || (r.info?.kills.length ?? 0) > 0)));
  const files = $derived(ed.project.media.filter((m) => m.kind !== "replay"));

  function when(ms: number): string {
    const d = new Date(ms), now = new Date();
    const day = d.toDateString() === now.toDateString() ? "Today" : d.toLocaleDateString(undefined, { day: "numeric", month: "short" });
    return `${day} ${d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}`;
  }

  /** A small movie while the mouse moves over a card. */
  function cover(s: Strip | null | undefined, at = 0.15): string {
    if (!s) return "";
    const i = Math.min(s.count - 1, Math.floor(at * s.count)), rows = Math.ceil(s.count / s.cols);
    const x = s.cols > 1 ? ((i % s.cols) / (s.cols - 1)) * 100 : 0, y = rows > 1 ? (Math.floor(i / s.cols) / (rows - 1)) * 100 : 0;
    return `background-image:url("${s.url}");background-size:${s.cols * 100}% ${rows * 100}%;background-position:${x}% ${y}%`;
  }
  let skim = $state<{ path: string; at: number } | null>(null);

  function grab(e: PointerEvent, d: Omit<NonNullable<typeof ed.drag>, "x" | "y">) {
    if (e.button !== 0) return;
    const x = e.clientX, y = e.clientY;
    const move = (m: PointerEvent) => {
      if (Math.hypot(m.clientX - x, m.clientY - y) < 6) return;
      ed.drag = { ...d, x: m.clientX, y: m.clientY };
      stop();
    };
    const stop = () => { removeEventListener("pointermove", move); removeEventListener("pointerup", stop); };
    addEventListener("pointermove", move);
    addEventListener("pointerup", stop);
  }

  async function bring() {
    const paths = await pick("open");
    if (paths.length) await ed.addFiles(paths);
  }

  const texts: { name: string; clip: Partial<Clip> }[] = [
    { name: "Title", clip: { text: { ...TEXT, text: "TITLE", size: 0.2, spacing: 0.02 }, animIn: "pop", animOut: "fade" } },
    { name: "Clean", clip: { text: { ...TEXT, text: "Clean text", size: 0.09, stroke: 0, shadow: 0.5 }, animIn: "fade", animOut: "fade" } },
    { name: "Caption", clip: { y: 0.36, text: { ...TEXT, text: "Caption", size: 0.07, stroke: 0, shadow: 0, box: 0.7 }, animIn: "up", animOut: "down" } },
    { name: "Impact", clip: { text: { ...TEXT, text: "CLUTCH", font: "Impact", bold: false, size: 0.24, stroke: 0.05 }, animIn: "zoom", animOut: "zoom" } },
    { name: "Lavender", clip: { text: { ...TEXT, text: "luka", size: 0.18, color: "#c9a6ff", stroke: 0.05, strokeColor: "#24123f" }, animIn: "blur", animOut: "blur" } },
    { name: "Corner name", clip: { x: -0.33, y: 0.4, text: { ...TEXT, text: "Player name", size: 0.055, stroke: 0.06 }, animIn: "left", animOut: "left" } },
  ];
  /** the effects shown before "More" */
  const EASY = ["punch", "shake", "flash", "drift"];
  const job = (r: Recording) => ed.jobs.find((j) => j.key.startsWith(r.key) && (j.state === "running" || j.state === "waiting"));
</script>

{#snippet fileCard(m: Media)}
  <button class="file" ondblclick={() => ed.place([m.path])} onpointerdown={(e) => grab(e, { label: m.name, paths: [m.path] })} title={m.path}>
    <span class="thumb" style={cover(ed.ready[m.id]?.strip)}>{#if m.kind === "audio"}<Music size={16} />{:else if !ed.ready[m.id]?.strip}<Picture size={16} />{/if}</span>
    <span class="what"><b>{m.name}</b><i>{m.kind === "image" ? `${m.width}×${m.height}` : clock(m.duration)}</i></span>
  </button>
{/snippet}

{#snippet rest()}<button class="more" aria-expanded={more} onclick={() => (more = !more)}><ChevronDown size={13} />{more ? "Less" : "More"}</button>{/snippet}

<aside class="library">
  <nav>
    {#each tabs as t (t.id)}
      <button class:on={ed.tab === t.id} onclick={() => { ed.tab = t.id; more = false; }}><t.icon size={17} strokeWidth={1.75} /><span>{t.label}</span></button>
    {/each}
  </nav>
  <div class="body">
    {#if ed.tab === "media"}
      <div class="bar">
        <label class="search"><Search size={13} /><input placeholder="Search recordings" bind:value={query} /></label>
        <button class="btn icon" class:lit={onlyKills} title="Only recordings with kills" onclick={() => (onlyKills = !onlyKills)}><Swords size={14} /></button>
      </div>
      <button class="btn import" title="Videos, music and pictures from this PC" onclick={bring}><Plus size={14} /> Add files</button>
      {#if files.length}
        <h4>In this project</h4>
        {#each files as m (m.id)}{@render fileCard(m)}{/each}
      {/if}
      <h4>Your recordings</h4>
      <div class="grid">
        {#each recordings as r (r.path)}
          {@const j = job(r)}
          <button class="rec" onclick={(e) => { if ((e.target as HTMLElement).closest(".add")) void ed.place([r.path]); }} ondblclick={(e) => { if (!(e.target as HTMLElement).closest(".add")) void ed.place([r.path]); }} onpointerdown={(e) => grab(e, { label: r.name, paths: [r.path] })}
            onpointermove={(e) => { const b = e.currentTarget.getBoundingClientRect(); skim = { path: r.path, at: (e.clientX - b.left) / b.width }; }} onpointerleave={() => (skim = null)}
            title={`${r.name}${r.mc ? `, Minecraft ${r.mc}` : ""}\nClick Add, or drag it to the timeline`}>
            <span class="pic" style={cover(r.strip, skim?.path === r.path ? skim.at : undefined)}>
              {#if !r.strip}<Film size={18} />{/if}
              {#if r.info?.kills.length}<em class="kills"><Swords size={10} /> {r.info.kills.length}</em>{/if}
              <em class="len">{r.info ? clock(r.info.duration) : r.error ? "?" : "…"}</em>
              <em class="add"><Plus size={12} /> Add</em>
              {#if j}<i class="progress" style:width={`${j.progress * 100}%`}></i>{/if}
            </span>
            <span class="date">{when(r.modified)}</span>
          </button>
        {:else}
          <p class="none">{ed.recordings.length ? "Nothing matches." : "No recordings yet. Press your record key in game, or turn on Instant Replay, and they show up here."}</p>
        {/each}
      </div>
    {:else if ed.tab === "text"}
      <p class="tip">Click one to add it at the white line.</p>
      <div class="grid">
        {#each texts as t (t.name)}
          <button class="textcard" onclick={() => ed.addText(structuredClone(t.clip))} onpointerdown={(e) => grab(e, { label: t.name, text: t.clip })}>
            <span style:font-family={`"${t.clip.text!.font}", sans-serif`} style:color={t.clip.text!.color} style:font-weight={t.clip.text!.bold ? 800 : 500} class:boxed={t.clip.text!.box > 0} class:edged={t.clip.text!.stroke > 0}>{t.clip.text!.text}</span>
            <small>{t.name}</small>
          </button>
        {/each}
      </div>
    {:else if ed.tab === "effects"}
      <p class="tip">Select a clip and click one, or drag it onto a clip.</p>
      <h4>Colors</h4>
      <div class="grid three">
        {#each LOOKS.slice(0, more ? 99 : 6) as l (l.name)}
          <button class="look" onclick={() => ed.addFx("color", l.p)}><span style:filter={`brightness(${1 + l.p.bright}) contrast(${l.p.contrast}) saturate(${l.p.sat}) sepia(${Math.max(0, l.p.warm) * 0.5}) hue-rotate(${l.p.warm < 0 ? 12 : 0}deg)`}></span><small>{l.name}</small></button>
        {/each}
      </div>
      <h4>Effects</h4>
      {#each FX.filter((f) => more || EASY.includes(f.type)) as f (f.type)}
        <button class="fx" onclick={() => ed.addFx(f.type, {}, f.hits && ed.focus?.media && ed.media.get(ed.focus.media)?.kills.length ? "kills" : undefined)} onpointerdown={(e) => grab(e, { label: f.name, fx: f.type })}><b>{f.name}</b><i>{f.hint}</i></button>
      {/each}
      {@render rest()}
    {:else if ed.tab === "transitions"}
      <p class="tip">Drag a clip over the end of the one before it. Then pick here how one becomes the other.</p>
      <div class="grid three">
        {#each TRANSITIONS.slice(0, more ? 99 : 9) as t (t.id)}
          <button class="trans" class:on={ed.focus?.trans === t.id && (ed.overlaps.get(ed.focus.id)?.before ?? 0) > 0} onclick={() => ed.setTransition(t.id)} onpointerdown={(e) => grab(e, { label: t.name, trans: t.id })}><span class={`demo ${t.id}`}><i></i><u></u></span><small>{t.name}</small></button>
        {/each}
      </div>
      {@render rest()}
    {:else}
      <Montage />
    {/if}
  </div>
</aside>

<style>
  .library { display: flex; min-height: 0; height: 100%; background: var(--surface-1); border-right: 1px solid var(--border); }
  nav { width: 66px; flex-shrink: 0; display: flex; flex-direction: column; gap: 2px; padding: 8px 5px; border-right: 1px solid var(--border); }
  nav button { display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 9px 0 7px; border: 0; border-radius: 8px; background: none; color: var(--text-3); font-size: 10.5px; font-weight: 500; transition: color var(--fast) var(--ease), background var(--fast) var(--ease); }
  nav button:hover { color: var(--text); }
  nav button.on { color: var(--text); background: var(--surface-3); }
  nav button.on :global(svg) { color: var(--lavender); }
  .body { flex: 1; min-width: 0; padding: 12px; overflow: hidden auto; }
  .bar { display: flex; gap: 6px; }
  .search { flex: 1; min-width: 0; display: flex; align-items: center; gap: 6px; height: 30px; padding: 0 9px; border: 1px solid var(--border-strong); border-radius: var(--radius); background: var(--bg-sunken); color: var(--text-3); }
  .search input { flex: 1; min-width: 0; border: 0; background: none; color: var(--text); outline: none; }
  .btn.lit { color: var(--text); border-color: var(--accent-line); background: var(--accent-soft); }
  .import { width: 100%; margin-top: 8px; }
  h4 { margin: 16px 0 8px; font-size: 12px; font-weight: 600; color: var(--text-2); }
  .grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
  .grid.three { grid-template-columns: repeat(3, minmax(0, 1fr)); }
  .rec, .file, .textcard, .fx, .trans, .look { border: 0; background: none; padding: 0; text-align: left; }
  /* cards out of sight are not drawn, and their pictures not unpacked */
  .rec { content-visibility: auto; contain-intrinsic-size: auto 104px; overflow-clip-margin: 4px; }
  .pic { position: relative; display: grid; place-items: center; aspect-ratio: 16/9; border-radius: 8px; background-color: var(--surface-3); color: var(--text-3); overflow: hidden; box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.06); }
  .rec:hover .pic { box-shadow: 0 0 0 1.5px var(--accent); }
  em { position: absolute; bottom: 4px; padding: 1px 5px; border-radius: 4px; background: rgba(8, 8, 10, 0.78); font-style: normal; font-size: 10.5px; color: #fff; font-variant-numeric: tabular-nums; }
  .len { right: 4px; }
  .kills { left: 4px; display: inline-flex; align-items: center; gap: 3px; color: var(--danger); }
  .add { top: 5px; right: 5px; bottom: auto; display: inline-flex; align-items: center; gap: 3px; height: 22px; padding: 0 8px 0 5px; border-radius: 6px; background: var(--accent); color: var(--on-accent); font-weight: 600; opacity: 0; }
  .rec:hover .add, .rec:focus-visible .add { opacity: 1; }
  .add:hover { background: var(--accent-hover); }
  .progress { position: absolute; left: 0; bottom: 0; height: 2px; background: var(--accent); }
  .date { display: block; margin-top: 4px; font-size: 11px; color: var(--text-2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .none { grid-column: 1/-1; color: var(--text-3); font-size: 12px; }
  .file { display: flex; align-items: center; gap: 9px; width: 100%; padding: 4px; border-radius: 6px; }
  .file:hover { background: var(--surface-3); }
  .thumb { width: 52px; height: 30px; flex-shrink: 0; display: grid; place-items: center; border-radius: 4px; background-color: var(--surface-3); color: var(--text-3); }
  .what { min-width: 0; display: flex; flex-direction: column; line-height: 1.3; }
  .what b { font-weight: 500; font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .what i { font-style: normal; font-size: 11px; color: var(--text-3); }
  .tip { margin-bottom: 10px; font-size: 12px; color: var(--text-3); }
  .textcard span { display: grid; place-items: center; height: 58px; border-radius: 8px; background: var(--surface-2); font-size: 17px; overflow: hidden; }
  .textcard span.boxed { font-size: 13px; }
  .textcard span.edged { text-shadow: 0 0 2px #000, 0 1px 2px #000, 0 0 3px #000; }
  .textcard:hover span, .trans:hover .demo, .look:hover span, .trans.on .demo { box-shadow: 0 0 0 1.5px var(--accent); }
  small { display: block; margin-top: 4px; font-size: 11px; color: var(--text-2); text-align: center; }
  .fx { display: block; width: 100%; padding: 8px 10px; margin-bottom: 4px; border-radius: 6px; background: var(--surface-2); }
  .fx:hover { background: var(--surface-3); }
  .fx b { display: block; font-size: 12.5px; font-weight: 500; }
  .fx i { font-style: normal; font-size: 11px; color: var(--text-3); }
  .look span { display: block; height: 44px; border-radius: 6px; background: linear-gradient(#7fb4e8 0 45%, #6da04c 45% 62%, #7a5a3c 62%); }
  .demo { position: relative; display: block; height: 40px; border-radius: 6px; overflow: hidden; background: #4a3580; }
  .demo i { position: absolute; inset: 0; background: #1f8a80; opacity: 0.5; }
  /* at rest: the look of the half-way point */
  .demo:is(.wipe-right, .wipe-left, .wipe-down, .wipe-up, .circle, .diagonal, .blinds, .push, .slide, .zoom, .spin, .glitch) i { opacity: 1; }
  .demo.wipe-right i { clip-path: inset(0 50% 0 0); }
  .demo.wipe-left i { clip-path: inset(0 0 0 50%); }
  .demo.wipe-down i { clip-path: inset(0 0 50% 0); }
  .demo.wipe-up i { clip-path: inset(50% 0 0 0); }
  .demo.circle i { clip-path: circle(32%); }
  .demo.diagonal i { clip-path: polygon(0 0, 100% 0, 0 100%); }
  .demo.blinds i { -webkit-mask: repeating-linear-gradient(90deg, #000 0 6px, transparent 6px 12px); mask: repeating-linear-gradient(90deg, #000 0 6px, transparent 6px 12px); }
  .demo:is(.push, .slide) i { transform: translateX(50%); }
  .demo.push { background: linear-gradient(90deg, #6d4bb0, #4a3580 50%); }
  .demo.slide i { box-shadow: -4px 0 8px rgba(0, 0, 0, 0.5); }
  .demo.zoom i { transform: scale(0.55); border-radius: 3px; }
  .demo.spin i { transform: rotate(-24deg) scale(0.62); }
  .demo.blur i { filter: blur(5px); inset: 6px 14px; opacity: 0.9; }
  .demo.glitch i { clip-path: polygon(0 12%, 70% 12%, 70% 30%, 100% 30%, 100% 52%, 24% 52%, 24% 74%, 86% 74%, 86% 90%, 0 90%); }
  .demo.black i { background: linear-gradient(90deg, #4a3580, #000 45% 55%, #1f8a80); opacity: 1; }
  .demo.white i { background: linear-gradient(90deg, #4a3580, #fff 45% 55%, #1f8a80); opacity: 1; }
  .demo u { display: none; }
  .trans:hover .demo i { animation: fade 1s linear infinite; }
  @keyframes fade { 20% { opacity: 0; } 70%, 100% { opacity: 1; } }
  @keyframes in-right { 0%, 15% { clip-path: inset(0 100% 0 0); } 75%, 100% { clip-path: inset(0); } }
  @keyframes in-left { 0%, 15% { clip-path: inset(0 0 0 100%); } 75%, 100% { clip-path: inset(0); } }
  @keyframes in-down { 0%, 15% { clip-path: inset(0 0 100% 0); } 75%, 100% { clip-path: inset(0); } }
  @keyframes in-up { 0%, 15% { clip-path: inset(100% 0 0 0); } 75%, 100% { clip-path: inset(0); } }
  @keyframes in-circle { 0%, 15% { clip-path: circle(0); } 75%, 100% { clip-path: circle(80%); } }
  @keyframes slide { 0%, 15% { transform: translateX(100%); } 75%, 100% { transform: none; } }
  @keyframes zoom { 0%, 15% { transform: scale(0.4); opacity: 0; } 75%, 100% { transform: none; opacity: 1; } }
  @keyframes spin { 0%, 15% { transform: rotate(-90deg) scale(1.6); opacity: 0; } 75%, 100% { transform: none; opacity: 1; } }
  @keyframes soft { 0% { filter: blur(0); opacity: 0; } 45% { filter: blur(6px); } 90%, 100% { filter: none; opacity: 1; } }
  @keyframes jump { 0%, 30% { opacity: 0; } 35% { opacity: 1; transform: translateX(6px); } 42% { opacity: 0; } 50% { opacity: 1; transform: translateX(-5px); } 60%, 100% { opacity: 1; transform: none; } }
  @keyframes dip { 0% { background: #1f8a80; opacity: 0; } 45% { background: #000; opacity: 1; } 90%, 100% { background: #1f8a80; opacity: 1; } }
  @keyframes glare { 0% { background: #1f8a80; opacity: 0; } 45% { background: #fff; opacity: 1; } 90%, 100% { background: #1f8a80; opacity: 1; } }
  .trans:hover .demo:is(.wipe-right, .wipe-left, .wipe-down, .wipe-up, .circle, .push, .slide, .diagonal, .blinds) i { opacity: 1; }
  .trans:hover .demo.wipe-right i, .trans:hover .demo.diagonal i, .trans:hover .demo.blinds i { animation: in-right 1s var(--ease) infinite; }
  .trans:hover .demo.wipe-left i { animation: in-left 1s var(--ease) infinite; }
  .trans:hover .demo.wipe-down i { animation: in-down 1s var(--ease) infinite; }
  .trans:hover .demo.wipe-up i { animation: in-up 1s var(--ease) infinite; }
  .trans:hover .demo.circle i { animation: in-circle 1s var(--ease) infinite; }
  .trans:hover .demo:is(.push, .slide) i { animation: slide 1s var(--ease) infinite; }
  .trans:hover .demo.zoom i { animation: zoom 1s var(--ease) infinite; }
  .trans:hover .demo.spin i { animation: spin 1s var(--ease) infinite; }
  .trans:hover .demo.blur i { animation: soft 1s linear infinite; }
  .trans:hover .demo.glitch i { animation: jump 1s steps(1) infinite; }
  .trans:hover .demo.black i { animation: dip 1s linear infinite; }
  .trans:hover .demo.white i { animation: glare 1s linear infinite; }
</style>

<script lang="ts">
  // The picture, the buttons under it, and handles on the picture to move, size and turn the selected clip.
  import { onMount } from "svelte";
  import Play from "@lucide/svelte/icons/play";
  import Pause from "@lucide/svelte/icons/pause";
  import SkipBack from "@lucide/svelte/icons/skip-back";
  import SkipForward from "@lucide/svelte/icons/skip-forward";
  import StepBack from "@lucide/svelte/icons/step-back";
  import StepForward from "@lucide/svelte/icons/step-forward";
  import Maximize from "@lucide/svelte/icons/maximize";
  import { ed } from "../lib/store.svelte";
  import { player } from "../lib/player";
  import { drawText } from "../lib/text";
  import { end, srcAt, valueAt } from "../lib/frame";
  import { clock } from "../lib/timeline";
  import type { Clip } from "../lib/types";
  import type { Strip } from "../lib/store.svelte";
  import { pointsOf, setKeyed } from "../lib/keys";

  let canvas: HTMLCanvasElement, stage = $state<HTMLDivElement>(), left: HTMLElement, right: HTMLElement;
  let w = $state(800), h = $state(450);
  let guide = $state({ x: false, y: false });
  const size = $derived.by(() => {
    const a = ed.project.width / ed.project.height, pad = 20, k = Math.min((w - pad * 2) / a, h - pad * 2);
    return { w: Math.max(20, k * a), h: Math.max(20, k) };
  });

  onMount(() => {
    player.onlevels = ([l, r]) => {
      left.style.transform = `scaleY(${Math.min(1, Math.sqrt(l))})`;
      right.style.transform = `scaleY(${Math.min(1, Math.sqrt(r))})`;
    };
    player.attach(canvas);
    void document.fonts.load('800 40px "Inter Variable"').then(() => player.touch());
    return () => player.detach();
  });
  $effect(() => {
    player.scale = Math.min(1, (size.h * devicePixelRatio) / ed.project.height);
    void [ed.project, ed.ready];
    player.touch();
  });

  /** The small picture a recording carries for second `at`, shown until there is a film of it. */
  function rough(s: Strip | null | undefined, at: number): string | null {
    if (!s) return null;
    const i = Math.max(0, Math.min(s.count - 1, Math.floor(at / s.step))), rows = Math.ceil(s.count / s.cols);
    const x = s.cols > 1 ? ((i % s.cols) / (s.cols - 1)) * 100 : 0, y = rows > 1 ? (Math.floor(i / s.cols) / (rows - 1)) * 100 : 0;
    const wide = s.w / s.h > size.w / size.h;
    return `aspect-ratio:${s.w}/${s.h};${wide ? "width" : "height"}:100%;background-image:url("${s.url}");background-size:${s.cols * 100}% ${rows * 100}%;background-position:${x}% ${y}%`;
  }

  const waiting = $derived.by(() => {
    for (const c of ed.project.events) {
      if (c.kind !== "media" || ed.time < c.start || ed.time >= end(c) || ed.trackOf(c)?.kind !== "video") continue;
      const r = ed.readyOf(c);
      if (r?.url) continue;
      const j = ed.jobs.find((x) => x.key === r?.id);
      void j?.progress; // more of it is there with every step
      if (r?.growing?.has(srcAt(c, ed.time - c.start))) continue;
      return { error: r?.error, progress: j?.progress ?? 0, left: j?.secondsLeft ?? null, running: j?.state === "running", rough: rough(r?.strip, srcAt(c, ed.time - c.start)) };
    }
    return null;
  });

  // ---------------------------------------------------------------- the frame around the selected clip

  const shown = $derived(ed.focus && !ed.playing && ed.trackOf(ed.focus)?.kind === "video" && ed.time >= ed.focus.start - 0.001 && ed.time < end(ed.focus) + 0.001 ? ed.focus : null);
  let textSize = new Map<string, { w: number; h: number }>();
  /** Size of what the clip shows, in fractions of the frame, before its own scale. */
  function extent(c: Clip): { w: number; h: number } {
    const p = ed.project;
    if (c.kind === "text") {
      const key = JSON.stringify(c.text) + p.width + "x" + p.height;
      let s = textSize.get(key);
      if (!s) {
        // the box around the drawn letters
        const k = 8, t = document.createElement("canvas");
        t.width = Math.ceil(p.width / k);
        t.height = Math.ceil(p.height / k);
        const g = t.getContext("2d", { willReadFrequently: true })!;
        g.drawImage(drawText(p, c), 0, 0, t.width, t.height);
        const d = g.getImageData(0, 0, t.width, t.height).data;
        let x = 0, y = 0;
        for (let i = 3, n = 0; i < d.length; i += 4, n++) if (d[i] > 20) { x = Math.max(x, Math.abs((n % t.width) - t.width / 2)); y = Math.max(y, Math.abs(Math.floor(n / t.width) - t.height / 2)); }
        s = { w: (x * 2 + 4) / t.width, h: (y * 2 + 4) / t.height };
        textSize = new Map([[key, s]]);
      }
      return s;
    }
    const m = c.media ? ed.media.get(c.media) : undefined;
    if (!m) return { w: 1, h: 1 };
    const frame = p.width / p.height, own = m.width / Math.max(1, m.height);
    const k = c.fit === "fill" ? Math.max(frame / own, 1) : Math.min(frame / own, 1);
    return { w: (own * k) / frame, h: k };
  }
  const frame = $derived.by(() => {
    if (!shown) return null;
    const t = ed.time - shown.start, e = extent(shown), s = valueAt(shown, "scale", t);
    return { x: (0.5 + valueAt(shown, "x", t)) * size.w, y: (0.5 + valueAt(shown, "y", t)) * size.h, w: e.w * s * size.w, h: e.h * s * size.h, r: valueAt(shown, "rot", t) };
  });

  /** Which camera point the playhead stands on. */
  const camera = $derived.by(() => {
    if (!shown?.keys) return null;
    const all = pointsOf(shown), i = all.findIndex((k) => Math.abs(k - (ed.time - shown.start)) < 0.012);
    return i < 0 ? null : { n: i + 1, of: all.length };
  });

  function drag(e: PointerEvent, what: "move" | "scale" | "turn") {
    e.preventDefault();
    e.stopPropagation();
    const c = shown!, t = ed.time - c.start, r = canvas.getBoundingClientRect();
    const cx = r.left + frame!.x, cy = r.top + frame!.y;
    const from = { x: valueAt(c, "x", t), y: valueAt(c, "y", t), scale: valueAt(c, "scale", t), rot: valueAt(c, "rot", t), d: Math.hypot(e.clientX - cx, e.clientY - cy), a: Math.atan2(e.clientY - cy, e.clientX - cx) };
    const set = (v: Partial<Record<"x" | "y" | "scale" | "rot", number>>) => ed.live((p) => { const k = p.events.find((x) => x.id === c.id)!; for (const [n, val] of Object.entries(v)) setKeyed(k, n as "x", t, val!); });
    const move = (m: PointerEvent) => {
      if (what === "move") {
        let x = from.x + (m.clientX - e.clientX) / size.w, y = from.y + (m.clientY - e.clientY) / size.h;
        guide = { x: !m.altKey && Math.abs(x) < 0.012, y: !m.altKey && Math.abs(y) < 0.012 };
        if (guide.x) x = 0;
        if (guide.y) y = 0;
        set({ x, y });
      } else if (what === "scale") {
        let s = Math.max(0.02, (from.scale * Math.hypot(m.clientX - cx, m.clientY - cy)) / Math.max(4, from.d));
        if (Math.abs(s - 1) < 0.02) s = 1;
        set({ scale: s });
      } else {
        let a = from.rot + ((Math.atan2(m.clientY - cy, m.clientX - cx) - from.a) * 180) / Math.PI;
        a = ((a + 540) % 360) - 180;
        const near = Math.round(a / 45) * 45;
        if (Math.abs(a - near) < 3) a = near;
        set({ rot: a });
      }
    };
    const up = () => { removeEventListener("pointermove", move); removeEventListener("pointerup", up); guide = { x: false, y: false }; ed.settle(); };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  }

  /** A click on the picture takes the topmost clip there. */
  function pickAt(e: PointerEvent) {
    const on = [...ed.project.tracks].filter((t) => t.kind === "video" && !t.mute && !t.lock);
    const r = canvas.getBoundingClientRect(), fx = (e.clientX - r.left) / size.w - 0.5, fy = (e.clientY - r.top) / size.h - 0.5;
    for (const t of on) {
      for (const c of ed.project.events.filter((x) => x.track === t.id && ed.time >= x.start && ed.time < end(x)).reverse()) {
        const k = ed.time - c.start, s = valueAt(c, "scale", k), q = extent(c);
        if (Math.abs(fx - valueAt(c, "x", k)) < (q.w * s) / 2 && Math.abs(fy - valueAt(c, "y", k)) < (q.h * s) / 2) return ed.select(c.id);
      }
    }
    ed.selected = [];
  }

  const cuts = $derived([...new Set([0, ed.length, ...ed.project.events.flatMap((c) => [c.start, end(c)])])].sort((a, b) => a - b));
  export function jump(dir: 1 | -1) {
    const t = dir > 0 ? cuts.find((x) => x > ed.time + 0.01) : cuts.findLast((x) => x < ed.time - 0.01);
    if (t !== undefined) { ed.seek(t); player.jumped(); }
  }
</script>

<section class="preview" aria-label="Preview">
  <div class="stage" bind:this={stage} bind:clientWidth={w} bind:clientHeight={h}>
    <div class="screen" style:width={`${size.w}px`} style:height={`${size.h}px`}>
      <canvas bind:this={canvas} onpointerdown={pickAt}></canvas>
      {#if guide.x}<div class="guide v"></div>{/if}
      {#if guide.y}<div class="guide h"></div>{/if}
      {#if camera}<div class="flag">Camera point {camera.n} of {camera.of}</div>{/if}
      {#if frame && shown}
        <div class="handles" role="presentation" style:left={`${frame.x - frame.w / 2}px`} style:top={`${frame.y - frame.h / 2}px`} style:width={`${frame.w}px`} style:height={`${frame.h}px`} style:transform={`rotate(${frame.r}deg)`} onpointerdown={(e) => drag(e, "move")}>
          {#each ["tl", "tr", "bl", "br"] as k (k)}<i class={k} role="presentation" onpointerdown={(e) => drag(e, "scale")}></i>{/each}
          <i class="turn" role="presentation" onpointerdown={(e) => drag(e, "turn")}></i>
        </div>
      {/if}
      {#if waiting}
        {#if waiting.rough}<div class="rough"><i style={waiting.rough}></i></div>{/if}
        <div class="wait" class:low={waiting.rough}>
          {#if waiting.error}<b>This clip could not be prepared</b><span>{waiting.error}</span>
          {:else}
            <b>Drawing this recording</b>
            <div class="bar"><i style:width={`${waiting.progress * 100}%`}></i></div>
            <span>{waiting.running ? (waiting.left ? `About ${Math.ceil(waiting.left)} s left` : "Starting the game in the background") : "Waiting for its turn"}. You can edit already.</span>
          {/if}
        </div>
      {/if}
    </div>
    <div class="meter" aria-hidden="true"><b><i bind:this={left}></i></b><b><i bind:this={right}></i></b></div>
  </div>
  <div class="transport">
    <span class="time"><b>{clock(ed.time, true)}</b> / {clock(ed.length, true)}</span>
    <div class="buttons">
      <button title="Previous cut (Up)" onclick={() => jump(-1)}><SkipBack size={16} /></button>
      <button title="One frame back (Left)" onclick={() => { ed.playing = false; ed.seek(ed.time - 1 / ed.project.fps); }}><StepBack size={16} /></button>
      <button class="play" title="Play (Space)" onclick={() => (ed.playing = !ed.playing)}>{#if ed.playing}<Pause size={18} fill="currentColor" />{:else}<Play size={18} fill="currentColor" />{/if}</button>
      <button title="One frame on (Right)" onclick={() => { ed.playing = false; ed.seek(ed.time + 1 / ed.project.fps); }}><StepForward size={16} /></button>
      <button title="Next cut (Down)" onclick={() => jump(1)}><SkipForward size={16} /></button>
    </div>
    <div class="side">
      <button class="format" title="Shape of the video" onclick={() => (ed.dialog = "project")}>{ed.project.width}×{ed.project.height}</button>
      <button title="Full screen (F)" onclick={() => (document.fullscreenElement ? document.exitFullscreen() : stage?.requestFullscreen())}><Maximize size={15} /></button>
    </div>
  </div>
</section>

<style>
  .preview { display: flex; flex-direction: column; min-width: 0; min-height: 0; height: 100%; background: var(--bg); }
  .stage { position: relative; flex: 1; min-height: 0; display: grid; place-items: center; overflow: hidden; }
  .screen { position: relative; background: #000; box-shadow: 0 0 0 1px var(--border); }
  canvas { width: 100%; height: 100%; display: block; }
  .handles { position: absolute; border: 1.5px solid var(--accent); cursor: move; }
  .handles i { position: absolute; width: 11px; height: 11px; border-radius: 50%; background: #fff; border: 2px solid var(--accent); }
  .tl { left: -6px; top: -6px; cursor: nwse-resize; }
  .tr { right: -6px; top: -6px; cursor: nesw-resize; }
  .bl { left: -6px; bottom: -6px; cursor: nesw-resize; }
  .br { right: -6px; bottom: -6px; cursor: nwse-resize; }
  .handles .turn { left: calc(50% - 5px); top: 14px; cursor: grab; background: var(--accent); border-color: #fff; }
  .flag { position: absolute; left: 10px; top: 10px; padding: 3px 9px; border-radius: 6px; background: rgba(8, 8, 10, 0.72); font-size: 12px; pointer-events: none; }
  .guide { position: absolute; background: var(--accent); pointer-events: none; }
  .guide.v { left: 50%; top: 0; bottom: 0; width: 1px; }
  .guide.h { top: 50%; left: 0; right: 0; height: 1px; }
  .wait { position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; padding: 20px; text-align: center; background: rgba(8, 8, 10, 0.82); pointer-events: none; }
  .wait.low { inset: auto 0 0 0; padding: 10px 16px; gap: 6px; background: rgba(8, 8, 10, 0.72); }
  .rough { position: absolute; inset: 0; display: grid; place-items: center; background: #000; pointer-events: none; }
  .rough i { display: block; background-repeat: no-repeat; }
  .wait b { font-size: 14px; }
  .wait span { font-size: 12px; color: var(--text-2); }
  .bar { width: min(260px, 70%); height: 4px; border-radius: 4px; background: var(--surface-3); overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--accent); transition: width 0.3s linear; }
  .meter { position: absolute; right: 7px; top: 20px; bottom: 20px; display: flex; gap: 2px; }
  .meter b { width: 3px; border-radius: 3px; background: var(--surface-2); overflow: hidden; }
  .meter i { display: block; width: 100%; height: 100%; transform: scaleY(0); transform-origin: bottom; background: linear-gradient(to top, var(--ok) 70%, var(--warn) 70% 90%, var(--danger) 90%); }
  .transport { display: grid; grid-template-columns: 1fr auto 1fr; align-items: center; height: 44px; padding: 0 10px; background: var(--surface-1); border-top: 1px solid var(--border); flex-shrink: 0; }
  .time { font-size: 12px; color: var(--text-3); font-variant-numeric: tabular-nums; }
  .time b { color: var(--text); font-size: 13px; font-weight: 600; }
  .buttons { display: flex; align-items: center; gap: 4px; }
  button { height: 30px; min-width: 30px; display: grid; place-items: center; border: 0; border-radius: var(--radius); background: none; color: var(--text-2); }
  button:hover { background: var(--surface-3); color: var(--text); }
  .play { width: 40px; height: 32px; background: var(--accent); color: var(--on-accent); margin: 0 6px; }
  .play:hover { background: var(--accent-hover); color: var(--on-accent); }
  .side { display: flex; justify-content: flex-end; align-items: center; gap: 4px; }
  .format { padding: 0 8px; font-size: 12px; font-variant-numeric: tabular-nums; }
</style>

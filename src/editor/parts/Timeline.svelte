<script lang="ts">
  // The timeline: tracks on the left, a canvas with the clips, one playhead over it.
  import { onMount } from "svelte";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import Volume2 from "@lucide/svelte/icons/volume-2";
  import VolumeX from "@lucide/svelte/icons/volume-x";
  import Lock from "@lucide/svelte/icons/lock";
  import Headphones from "@lucide/svelte/icons/headphones";
  import Scissors from "@lucide/svelte/icons/scissors";
  import Trash from "@lucide/svelte/icons/trash-2";
  import Diamond from "@lucide/svelte/icons/diamond";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import ZoomOut from "@lucide/svelte/icons/zoom-out";
  import Repeat from "@lucide/svelte/icons/repeat";
  import FoldHorizontal from "@lucide/svelte/icons/fold-horizontal";
  import Maximize from "@lucide/svelte/icons/maximize";
  import { ed, trimStart, closeGap } from "../lib/store.svelte";
  import { player } from "../lib/player";
  import { clamp, crop, end, played, srcEnd, valueAt, whenOf } from "../lib/frame";
  import { draw, hit, levelFrom, RULER, rowsOf, timeAt, tracksHeight, xOf, type Hit, type Scene } from "../lib/timeline";
  import { gameLook } from "../lib/people";
  import { movePoint, pointsOf } from "../lib/keys";
  import type { Clip, Project, Track } from "../lib/types";
  import Menu, { type Item } from "./Menu.svelte";

  let canvas: HTMLCanvasElement;
  let area: HTMLDivElement;
  let w = $state(800), h = $state(300), top = $state(0);
  let hover = $state.raw<Hit | null>(null);
  let snapAt = $state.raw<number | null>(null);
  let box = $state.raw<Scene["box"]>(null);
  let menu = $state.raw<{ x: number; y: number; items: Item[] } | null>(null);
  let pictures = $state(0);
  let renaming = $state("");

  const images = new Map<string, HTMLImageElement>();
  function image(url: string) {
    let i = images.get(url);
    if (!i) {
      i = new Image();
      i.onload = () => pictures++;
      i.src = url;
      images.set(url, i);
    }
    return i.complete && i.naturalWidth ? i : undefined;
  }

  const view = $derived({ zoom: ed.zoom, scroll: ed.scroll, top, w, h });
  const scene = $derived<Scene>({ p: ed.project, view, selected: new Set(ed.selected), overlaps: ed.overlaps, media: ed.media, ready: ed.readyOf, image, hover, point: ed.point, snap: snapAt, box });
  let queued = 0;
  $effect(() => {
    void [scene, ed.ready, pictures];
    cancelAnimationFrame(queued);
    queued = requestAnimationFrame(() => {
      const k = devicePixelRatio;
      if (canvas.width !== Math.round(w * k) || canvas.height !== Math.round(h * k)) {
        canvas.width = Math.round(w * k);
        canvas.height = Math.round(h * k);
      }
      const g = canvas.getContext("2d")!;
      g.setTransform(k, 0, 0, k, 0, 0);
      draw(g, scene);
    });
  });
  // the view follows the playhead while playing
  $effect(() => {
    if (!ed.playing) return;
    const x = (ed.time - ed.scroll) * ed.zoom;
    if (x > w - 40 || x < 0) ed.scroll = Math.max(0, ed.time - 40 / ed.zoom);
  });

  const maxTop = $derived(Math.max(0, tracksHeight(ed.project) - (h - RULER)));
  $effect(() => { if (top > maxTop) top = maxTop; });

  function zoomTo(z: number, x = w / 2) {
    const t = timeAt(view, x);
    ed.zoom = clamp(z, 1.2, 900);
    ed.scroll = Math.max(0, t - x / ed.zoom);
  }
  function fit() {
    ed.zoom = clamp((w - 60) / Math.max(1, ed.length), 1.2, 900);
    ed.scroll = 0;
  }
  onMount(() => { if (ed.length) fit(); });
  let fitted = ed.fit;
  $effect(() => { if (ed.fit !== fitted) { fitted = ed.fit; fit(); } });

  function wheel(e: WheelEvent) {
    e.preventDefault();
    const { x } = at(e);
    if (e.altKey || e.offsetX < 0) top = clamp(top + e.deltaY, 0, maxTop);
    else if (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) ed.scroll = Math.max(0, ed.scroll + (e.deltaX || e.deltaY) / ed.zoom);
    else zoomTo(ed.zoom * Math.exp(-e.deltaY * 0.0016), x);
  }

  const at = (e: { clientX: number; clientY: number }) => {
    const r = canvas.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };

  // ---------------------------------------------------------------- snapping

  /** The offset that puts one of `points` on something worth hitting, if anything is near. */
  function snapping(points: number[], skip: Set<string>, kills: number[] = [], off = false): number {
    snapAt = null;
    if (!ed.snap || off) return 0;
    const p = ed.project, reach = 8 / ed.zoom;
    const marks = p.markers.map((m) => m.t);
    const targets = [0, ed.time, ...marks];
    if (p.loop.on) targets.push(p.loop.a, p.loop.b);
    for (const c of p.events) {
      if (skip.has(c.id)) continue;
      targets.push(c.start, end(c));
    }
    let best = reach, by = 0;
    const test = (from: number[], to: number[]) => {
      for (const a of from) for (const b of to) if (Math.abs(b - a) < best) { best = Math.abs(b - a); by = b - a; snapAt = b; }
    };
    test(points, targets);
    test(kills, marks);
    return by;
  }

  // ---------------------------------------------------------------- mouse

  type Move = (e: PointerEvent) => void;
  let moving: { move: Move; up?: Move } | null = null;
  let downAt = { x: 0, y: 0 };

  function begin(e: PointerEvent, move: Move, up?: Move) {
    canvas.setPointerCapture(e.pointerId);
    moving = { move, up };
  }

  function scrub(e: PointerEvent) {
    ed.seek(timeAt(view, at(e).x));
    player.jumped();
  }

  function down(e: PointerEvent) {
    menu = null;
    downAt = at(e);
    const { x, y } = downAt, f = hit(scene, x, y);
    if (e.button === 1) {
      const from = { scroll: ed.scroll, top };
      return begin(e, (m) => { ed.scroll = Math.max(0, from.scroll - (at(m).x - x) / ed.zoom); top = clamp(from.top - (at(m).y - y), 0, maxTop); });
    }
    if (e.button === 2) return;
    if (f.part === "ruler") {
      if (e.shiftKey) {
        const a = timeAt(view, x);
        return begin(e, (m) => { const b = timeAt(view, at(m).x); ed.live((p) => (p.loop = { a: Math.max(0, Math.min(a, b)), b: Math.max(a, b), on: Math.abs(b - a) > 0.05 })); }, () => ed.settle());
      }
      scrub(e);
      return begin(e, scrub);
    }
    if (f.part === "loopA" || f.part === "loopB") {
      return begin(e, (m) => {
        let t = timeAt(view, at(m).x);
        t += snapping([t], new Set(), [], m.altKey);
        ed.live((p) => { if (f.part === "loopA") p.loop.a = clamp(t, 0, p.loop.b - 0.05); else p.loop.b = Math.max(p.loop.a + 0.05, t); });
      }, () => ed.settle());
    }
    if (f.part === "empty") {
      ed.point = null;
      if (!e.ctrlKey) ed.selected = [];
      const keep = ed.selected, t0 = timeAt(view, x), y0 = y;
      return begin(e, (m) => {
        const q = at(m), x0 = xOf(view, t0);
        if (Math.hypot(q.x - x0, q.y - y0) < 4 && !box) return;
        box = { x: Math.min(x0, q.x), y: Math.min(y0, q.y), w: Math.abs(q.x - x0), h: Math.abs(q.y - y0) };
        const a = timeAt(view, box.x), b = timeAt(view, box.x + box.w), rows = rowsOf(ed.project, view);
        const tracks = new Set(rows.filter((r) => r.y < box!.y + box!.h && r.y + r.track.h > box!.y).map((r) => r.track.id));
        ed.selected = [...new Set([...keep, ...ed.withLinked(ed.project.events.filter((c) => tracks.has(c.track) && c.start < b && end(c) > a).map((c) => c.id))])];
      }, () => { if (!box) ed.seek(t0); player.jumped(); box = null; });
    }
    const c = f.clip!, track = f.track!;
    if (f.part === "point" && !e.ctrlKey) {
      const t = f.t!;
      ed.playing = false;
      if (!ed.selected.includes(c.id)) ed.select(c.id);
      ed.point = { id: c.id, t };
      ed.seek(c.start + t);
      player.jumped();
      let moved = false;
      return begin(e, (m) => {
        const q = at(m);
        if (!moved && Math.abs(q.x - x) < 4) return;
        moved = true;
        let to = t + (q.x - x) / ed.zoom;
        to += snapping([c.start + to], new Set(), [], m.altKey);
        ed.live((p) => (to = movePoint(p.events.find((k) => k.id === c.id)!, t, to)));
        ed.point = { id: c.id, t: to };
        ed.seek(c.start + to);
      }, done);
    }
    ed.point = null;
    const was = ed.selected.includes(c.id);
    if (e.ctrlKey && f.part === "body") { ed.select(c.id, true); return; }
    if (e.altKey && f.part === "body") ed.selected = [c.id]; // one half of a linked pair
    else if (!was) ed.select(c.id);
    if (track.lock) return;
    const ids = new Set(ed.selected);
    if (f.part === "left" || f.part === "right") return begin(e, (m) => trim(m, c, f.part === "left", ids), done);
    if (f.part === "fadeIn" || f.part === "fadeOut") {
      return begin(e, (m) => {
        const t = timeAt(view, at(m).x), v = clamp(f.part === "fadeIn" ? t - c.start : end(c) - t, 0, c.dur);
        ed.live((p) => { for (const x of p.events) if (ids.has(x.id)) x[f.part as "fadeIn"] = Math.min(v < 0.03 ? 0 : v, x.dur); });
      }, done);
    }
    if (f.part === "level") {
      return begin(e, (m) => {
        const row = rowsOf(ed.project, view).find((r) => r.track.id === track.id)!;
        let v = levelFrom(track, row.y, at(m).y);
        if (Math.abs(v - 1) < 0.05) v = 1;
        ed.live((p) => { for (const x of p.events) if (ids.has(x.id) && p.tracks.find((t) => t.id === x.track)?.kind === track.kind) { if (track.kind === "audio") x.gain = v; else x.opacity = v; } });
      }, done);
    }
    let copied = false, moved = false;
    begin(e, (m) => {
      const q = at(m);
      if (!moved && Math.hypot(q.x - downAt.x, q.y - downAt.y) < 4) return;
      if (!moved && m.shiftKey) copied = true;
      moved = true;
      move(m, c, ids, copied);
    }, () => { done(); if (!moved && was && !e.altKey) ed.select(c.id); });
  }

  function done() {
    snapAt = null;
    ed.settle();
  }

  function move(e: PointerEvent, c: Clip, ids: Set<string>, copy: boolean) {
    const p0 = ed.project, q = at(e);
    const base = started(p0, ids);
    const grabbed = base.find((x) => x.id === c.id)!;
    let by = (q.x - downAt.x) / ed.zoom;
    by = Math.max(by, -Math.min(...base.map((x) => x.start)));
    const points = base.flatMap((x) => [x.start + by, end(x) + by]);
    const kills = base.flatMap((x) => (ed.media.get(x.media ?? "")?.kills ?? []).map((k) => whenOf(x, k.t)).filter((t): t is number => t !== null).map((t) => t + x.start + by));
    by += snapping(points, ids, kills, e.altKey);
    const kind = p0.tracks.find((t) => t.id === grabbed.track)!.kind;
    const same = p0.tracks.filter((t) => t.kind === kind);
    const row = rowsOf(p0, view).find((r) => q.y >= r.y && q.y < r.y + r.track.h + 3);
    let shift = row && row.track.kind === kind ? same.indexOf(row.track) - same.findIndex((t) => t.id === grabbed.track) : 0;
    const rowsMoved = base.filter((x) => p0.tracks.find((t) => t.id === x.track)!.kind === kind).map((x) => same.findIndex((t) => t.id === x.track) + shift);
    if (rowsMoved.some((i) => i < 0 || i >= same.length || same[i].lock)) shift = 0;
    ed.live((p) => {
      for (const x of [...p.events]) {
        if (!ids.has(x.id)) continue;
        if (copy) p.events.push({ ...structuredClone(x), id: x.id + "c", link: x.link && x.link + "c" });
        x.start = Math.max(0, x.start + by);
        const i = same.findIndex((t) => t.id === x.track);
        if (i >= 0 && shift) x.track = same[i + shift].id;
      }
    });
  }

  /** The clips as they were when the drag began. */
  let origin: { ids: Set<string>; clips: Clip[] } | null = null;
  function started(p: Project, ids: Set<string>): Clip[] {
    if (origin?.ids !== ids) origin = { ids, clips: p.events.filter((x) => ids.has(x.id)) };
    return origin.clips;
  }

  function trim(e: PointerEvent, c: Clip, left: boolean, ids: Set<string>) {
    const base = started(ed.project, ids), me = base.find((x) => x.id === c.id)!;
    let t = timeAt(view, at(e).x);
    t += snapping([t], ids, [], e.altKey);
    const list = base.filter((x) => (left ? Math.abs(x.start - me.start) : Math.abs(end(x) - end(me))) < 0.002);
    if (e.ctrlKey) {
      // stretch: the same pictures over another length
      const dur = Math.max(0.05, left ? end(me) - t : t - me.start);
      return ed.live((p) => {
        for (const x of p.events) {
          const b = list.find((y) => y.id === x.id);
          if (!b) continue;
          // no part of it faster than 20 or slower than 0.05
          const speeds = b.ramp?.map((r) => r.v) ?? [b.speed];
          const d = clamp((b.dur * dur) / me.dur, (b.dur * Math.max(...speeds)) / 20, (b.dur * Math.min(...speeds)) / 0.05), k = d / b.dur;
          x.speed = b.kind === "media" ? b.speed / k : b.speed;
          if (b.ramp) x.ramp = b.ramp.map((r) => ({ t: r.t, v: r.v / k }));
          for (const keys of Object.values(x.keys ?? {})) for (const y of keys) y.t *= k;
          if (left) x.start = end(b) - d;
          x.dur = d;
        }
      });
    }
    ed.live((p) => {
      let grew = 0;
      for (const x of p.events) {
        const b = list.find((y) => y.id === x.id);
        if (!b) continue;
        const m = b.media ? ed.media.get(b.media) : undefined, still = b.kind !== "media" || m?.kind === "image";
        if (left) {
          const speed = b.ramp?.[0]?.v ?? b.speed;
          const lo = still ? 0 : Math.max(0, b.start - b.in / speed);
          trimStart(x, clamp(t, lo, end(b) - 0.03));
          if (still) x.in = 0;
        } else {
          const room = still ? Infinity : b.ramp ? 1e6 : (m ? m.duration - b.in : srcEnd(b) - b.in) / b.speed;
          crop(x, 0, clamp(t - b.start, 0.03, room));
          if (b.ramp) ed.keepInside(x);
          grew = x.dur - b.dur;
        }
        x.fadeIn = Math.min(x.fadeIn, x.dur);
        x.fadeOut = Math.min(x.fadeOut, x.dur);
      }
      if (ed.ripple && !left) for (const x of p.events) if (!list.some((y) => y.id === x.id) && x.start >= end(me) - 0.002) x.start = Math.max(0, x.start + grew);
    });
  }

  function pointer(e: PointerEvent) {
    if (moving) return moving.move(e);
    const q = at(e);
    hover = hit(scene, q.x, q.y);
  }
  function up(e: PointerEvent) {
    const m = moving;
    moving = null;
    origin = null;
    m?.up?.(e);
  }

  const cursor = $derived(
    hover?.track?.lock ? "not-allowed"
    : hover?.part === "left" || hover?.part === "right" || hover?.part === "loopA" || hover?.part === "loopB" ? "ew-resize"
    : hover?.part === "level" ? "ns-resize"
    : hover?.part === "fadeIn" || hover?.part === "fadeOut" || hover?.part === "point" ? "pointer"
    : hover?.part === "body" ? "grab" : "default");

  function context(e: MouseEvent) {
    e.preventDefault();
    const q = at(e), f = hit(scene, q.x, q.y), t = timeAt(view, q.x);
    if (f.part === "ruler") {
      menu = { x: e.clientX, y: e.clientY, items: [
        { label: "Add or remove a marker", keys: "M", run: () => ed.addMarker(ed.time) },
        { label: "Loop starts here", keys: "I", run: () => ed.edit((p) => (p.loop = { a: t, b: Math.max(p.loop.b, t + 1), on: true })) },
        { label: "Loop ends here", keys: "O", run: () => ed.edit((p) => (p.loop = { a: Math.min(p.loop.a, t - 0.1), b: t, on: true })) },
        "-",
        { label: "Remove all beat markers", run: () => ed.edit((p) => (p.markers = p.markers.filter((m) => m.label !== "beat"))) },
        { label: "Remove all markers", run: () => ed.edit((p) => (p.markers = [])) },
      ] };
      return;
    }
    const c = f.clip;
    if (!c) {
      menu = { x: e.clientX, y: e.clientY, items: [
        { label: "Paste", keys: "Ctrl+V", run: () => ed.paste(t) },
        { label: "Add text here", run: () => ed.addText({}, t) },
        { label: "Add a color here", run: () => addColor(t, f.track?.kind === "video" ? f.track.id : undefined) },
        ...(f.track ? [{ label: "Close this gap", run: () => gap(f.track!.id, t) }] : []),
        "-",
        { label: "Add a video track", run: () => ed.addTrack("video") },
        { label: "Add a sound track", run: () => ed.addTrack("audio") },
      ] };
      return;
    }
    if (!ed.selected.includes(c.id)) ed.select(c.id);
    if (f.part === "point") {
      const k = f.t!;
      ed.point = { id: c.id, t: k };
      menu = { x: e.clientX, y: e.clientY, items: [
        { label: "Go to this camera point", run: () => { ed.seek(c.start + k); player.jumped(); } },
        { label: "Delete this camera point", keys: "Del", run: () => ed.removePoint(c.id, k) },
        ...(pointsOf(c).length > 1 ? [{ label: "Delete all camera points", run: () => ed.edit((p) => { const x = p.events.find((y) => y.id === c.id)!; for (const n of ["scale", "x", "y", "rot", "opacity"] as const) x[n] = valueAt(x, n, k); delete x.keys; }) }] : []),
      ] };
      return;
    }
    ed.point = null;
    const m = c.media ? ed.media.get(c.media) : undefined, r = ed.readyOf(c);
    menu = { x: e.clientX, y: e.clientY, items: [
      ...(r?.error && m ? [{ label: "Try to get it ready again", run: () => ed.retry(m, gameLook(c)) } as Item, "-" as Item] : []),
      ...(f.track?.kind === "video" ? [{ label: "Add a camera point here", keys: "K", run: () => { ed.seek(t); player.jumped(); ed.addPoint(); } }] : []),
      { label: "Split at the white line", keys: "S", run: () => ed.split() },
      { label: "Cut", keys: "Ctrl+X", run: () => { ed.copy(); ed.remove(); } },
      { label: "Copy", keys: "Ctrl+C", run: () => ed.copy() },
      { label: "Paste its look onto the selection", keys: "Ctrl+Shift+V", run: () => ed.pasteLook() },
      { label: "Duplicate", keys: "Ctrl+D", run: () => ed.duplicate() },
      "-",
      { label: c.link ? "Unlink picture and sound" : "Link the selected clips", keys: "U", run: () => ed.link(!c.link) },
      { label: "Freeze this moment for 1 s", run: () => freeze(c, t) },
      ...(m?.kind === "audio" ? [{ label: "Mark its beats", run: () => void ed.markBeats(m) }] : []),
      "-",
      { label: "Delete", keys: "Del", run: () => ed.remove(false) },
      { label: "Delete and close the gap", keys: "Shift+Del", run: () => ed.remove(true) },
    ] };
  }

  const loop = () => ed.edit((p) => (p.loop = { a: p.loop.a, b: p.loop.b > p.loop.a ? p.loop.b : ed.length, on: !p.loop.on }));

  /** What is not needed for every edit. */
  function tools(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4, items: [
      { label: "Clips stick to each other", keys: "N", on: ed.snap, run: () => (ed.snap = !ed.snap) },
      { label: "Close gaps by itself", keys: "R", on: ed.ripple, run: () => (ed.ripple = !ed.ripple) },
      { label: "Play a part in a loop", keys: "L", on: ed.project.loop.on, run: loop },
      "-",
      { label: "Add a marker here", keys: "M", run: () => ed.addMarker() },
      { label: "Add a video track", run: () => ed.addTrack("video") },
      { label: "Add a sound track", run: () => ed.addTrack("audio") },
      "-",
      { label: "All shortcuts", keys: "?", run: () => (ed.dialog = "keys") },
    ] };
  }

  function trackMenu(e: MouseEvent, track: Track) {
    e.preventDefault();
    const move = (by: number) => ed.edit((p) => { const i = p.tracks.findIndex((t) => t.id === track.id); if (p.tracks[i + by]?.kind === track.kind) p.tracks.splice(i + by, 0, ...p.tracks.splice(i, 1)); });
    menu = { x: e.clientX, y: e.clientY, items: [
      { label: track.kind === "video" ? "Show only this track" : "Play only this track", on: track.solo, run: () => ed.track(track.id, (t) => (t.solo = !t.solo)) },
      { label: "Lock, so nothing moves", on: track.lock, run: () => ed.track(track.id, (t) => (t.lock = !t.lock)) },
      "-",
      { label: "Rename", run: () => (renaming = track.id) },
      { label: track.h > 60 ? "Make it small" : "Make it tall", run: () => ed.track(track.id, (t) => (t.h = t.h > 60 ? 44 : 84)) },
      { label: "Move up", run: () => move(-1) },
      { label: "Move down", run: () => move(1) },
      "-", { label: "Delete the track", run: () => ed.removeTrack(track.id) },
    ] };
  }

  function addColor(t: number, track?: string) {
    ed.addText({ kind: "solid", text: undefined, color: "#000000", animIn: "none", animOut: "none", track: track ?? "" }, t);
  }

  function gap(track: string, t: number) {
    const p = ed.project, on = p.events.filter((c) => c.track === track);
    const a = Math.max(0, ...on.filter((c) => end(c) <= t).map(end)), b = Math.min(...on.filter((c) => c.start >= t).map((c) => c.start));
    if (Number.isFinite(b) && b > a) ed.edit((q) => closeGap(q, a, b));
  }

  /** Holds one picture: the clip is split and a nearly standing piece is put between the halves. */
  function freeze(c: Clip, t: number) {
    const src = c.in + played(c, clamp(t - c.start, 0, c.dur));
    const len = 1;
    ed.selected = ed.withLinked([c.id]);
    ed.split(t);
    ed.edit((p) => {
      for (const x of p.events) if (x.start >= t - 0.001) x.start += len;
      const i = p.events.find((x) => x.id === c.id)!;
      p.events.push({ ...structuredClone(i), id: Date.now().toString(36) + "f", start: t, dur: len, in: Math.max(0, src - 0.026), speed: 0.05, ramp: undefined, link: undefined, fadeIn: 0, fadeOut: 0, trans: "fade" });
    });
  }

  // ---------------------------------------------------------------- things dropped from the library

  const landing = $derived.by(() => {
    const d = ed.drag;
    if (!d || !canvas) return null;
    const r = canvas.getBoundingClientRect(), x = d.x - r.left, y = d.y - r.top;
    if (x < 0 || y < 0 || x > w || y > h) return null;
    const row = rowsOf(ed.project, view).find((k) => y >= k.y && y < k.y + k.track.h + 3);
    let t = Math.max(0, timeAt(view, x));
    if (ed.snap) for (const c of ed.project.events) for (const k of [c.start, end(c)]) if (Math.abs(k - t) < 9 / ed.zoom) t = k;
    return { t, track: row?.track, y: row?.y ?? RULER, clip: hit(scene, x, y).clip };
  });

  export function drop() {
    const d = ed.drag, l = landing;
    ed.drag = null;
    if (!d || !l) return;
    if (d.paths) void ed.place(d.paths, l.t, l.track?.id, d.range);
    else if (d.text) ed.addText({ ...structuredClone(d.text), track: l.track?.kind === "video" ? l.track.id : "" }, l.t);
    else if (l.clip) {
      ed.select(l.clip.id);
      if (d.fx) ed.addFx(d.fx);
      if (d.trans) ed.setTransition(d.trans);
    }
  }
</script>

<svelte:window onpointerup={() => ed.drag && drop()} onpointermove={(e) => ed.drag && (ed.drag = { ...ed.drag, x: e.clientX, y: e.clientY })} />

<section class="timeline" aria-label="Timeline">
  <div class="tools">
    <button class="tool" title="Cut the clip in two at the white line (S)" disabled={!ed.project.events.length} onclick={() => ed.split()}><Scissors size={14} /> Split</button>
    <button class="tool" title="Delete the selected clip (Del)" disabled={!ed.selected.length} onclick={() => ed.remove()}><Trash size={14} /> Delete</button>
    <button class="tool" title="Keep how the picture looks here. It glides from camera point to camera point (K)" disabled={!ed.project.events.length} onclick={() => ed.addPoint()}><Diamond size={13} /> Add camera point</button>
    <button class="tool" title="Tracks, markers, loop and how clips behave" aria-haspopup="menu" onclick={tools}><Ellipsis size={15} /> More</button>
    {#if ed.project.loop.on}<button class="tool on" title="Only the loop plays. Click to turn it off (L)" onclick={loop}><Repeat size={13} /> Loop</button>{/if}
    {#if ed.ripple}<button class="tool on" title="Deleting and trimming moves what follows. Click to turn it off (R)" onclick={() => (ed.ripple = false)}><FoldHorizontal size={13} /> Close gaps</button>{/if}
    <span class="grow"></span>
    <ZoomOut size={14} />
    <input class="zoom" type="range" min="0" max="100" title="Zoom (wheel on the timeline)" aria-label="Zoom" value={(Math.log(ed.zoom / 1.2) / Math.log(750)) * 100} style:--p={`${(Math.log(ed.zoom / 1.2) / Math.log(750)) * 100}%`} oninput={(e) => zoomTo(1.2 * 750 ** (+e.currentTarget.value / 100), Math.max(0, xOf(view, ed.time)))} />
    <button class="tool" title="Show everything (Shift+Z)" onclick={fit}><Maximize size={14} /></button>
  </div>
  <div class="work">
    <div class="heads" onwheel={(e) => { e.preventDefault(); top = clamp(top + e.deltaY, 0, maxTop); }}>
      <div class="corner">Tracks</div>
      <div class="clipper">
        {#each rowsOf(ed.project, view) as { track, y } (track.id)}
          <div class="head" style:top={`${y - RULER}px`} style:height={`${track.h}px`} role="group"
            oncontextmenu={(e) => trackMenu(e, track)}>
            {#if renaming === track.id}
              <!-- svelte-ignore a11y_autofocus -->
              <input class="name" autofocus value={track.name} onblur={(e) => { const v = e.currentTarget.value.trim(); renaming = ""; if (v && v !== track.name) ed.track(track.id, (t) => (t.name = v)); }} onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()} />
            {:else}
              <button class="name" title="Double-click to rename" ondblclick={() => (renaming = track.id)}>{track.name}</button>
            {/if}
            <div class="switches">
              <button class:off={track.mute} title={track.kind === "video" ? "Show or hide" : "Mute"} onclick={() => ed.track(track.id, (t) => (t.mute = !t.mute))}>
                {#if track.kind === "video"}{#if track.mute}<EyeOff size={13} />{:else}<Eye size={13} />{/if}{:else if track.mute}<VolumeX size={13} />{:else}<Volume2 size={13} />{/if}
              </button>
              {#if track.solo}<button class="lit" title="Only this track. Click to turn it off" onclick={() => ed.track(track.id, (t) => (t.solo = false))}><Headphones size={13} /></button>{/if}
              {#if track.lock}<button class="lit" title="Locked. Click to unlock" onclick={() => ed.track(track.id, (t) => (t.lock = false))}><Lock size={13} /></button>{/if}
              {#if track.kind === "audio"}
                <input type="range" min="0" max="2" step="0.01" value={track.gain} title={`Volume ${Math.round(track.gain * 100)}%`} oninput={(e) => { const v = +e.currentTarget.value; ed.live((p) => (p.tracks.find((t) => t.id === track.id)!.gain = v)); }} onchange={() => ed.settle()} ondblclick={() => ed.track(track.id, (t) => (t.gain = 1))} style:--p={`${track.gain * 50}%`} />
              {/if}
              <button class="dots" title="More" aria-haspopup="menu" onclick={(e) => trackMenu(e, track)}><Ellipsis size={13} /></button>
            </div>
          </div>
        {/each}
      </div>
    </div>
    <div class="area" bind:this={area} bind:clientWidth={w} bind:clientHeight={h}>
      <canvas bind:this={canvas} style:cursor onpointerdown={down} onpointermove={pointer} onpointerup={up} onpointercancel={up} onpointerleave={() => !moving && (hover = null)} onwheel={wheel} oncontextmenu={context}></canvas>
      <div class="playhead" style:transform={`translateX(${xOf(view, ed.time)}px)`} class:hidden={ed.time < ed.scroll - 0.001}><i></i></div>
      {#if landing}
        <div class="landing" style:left={`${xOf(view, landing.t)}px`} style:top={`${landing.y}px`} style:height={`${landing.track?.h ?? 60}px`}></div>
      {/if}
      {#if !ed.project.events.length}
        <div class="hint"><b>Drag a recording here</b><span>or point at one on the left and click Add</span></div>
      {/if}
    </div>
  </div>
</section>
{#if menu}<Menu {...menu} close={() => (menu = null)} />{/if}

<style>
  .timeline { display: flex; flex-direction: column; min-height: 0; height: 100%; background: var(--bg-sunken); border-top: 1px solid var(--border); }
  .tools { display: flex; align-items: center; gap: 2px; height: 36px; padding: 0 8px; border-bottom: 1px solid var(--border); background: var(--surface-1); flex-shrink: 0; }
  .tools > :global(svg) { margin-right: 4px; color: var(--text-4); }
  .tool { display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-width: 28px; height: 26px; padding: 0 8px; border: 0; border-radius: var(--radius-sm); font-size: 12px; font-weight: 500; background: transparent; color: var(--text-2); transition: background var(--fast) var(--ease), color var(--fast) var(--ease); }
  .tool:hover:not(:disabled) { background: var(--surface-3); color: var(--text); }
  .tool:disabled { opacity: 0.35; }
  .tool.on { color: var(--lavender); background: var(--accent-soft); }
  .grow { flex: 1; }
  .zoom { width: 110px; }
  .work { flex: 1; display: flex; min-height: 0; }
  .heads { width: 168px; flex-shrink: 0; border-right: 1px solid var(--border); background: var(--surface-1); display: flex; flex-direction: column; }
  .corner { height: 30px; padding: 0 10px; display: flex; align-items: center; font-size: 11px; color: var(--text-3); border-bottom: 1px solid var(--border); flex-shrink: 0; }
  .clipper { position: relative; flex: 1; overflow: hidden; }
  .head { position: absolute; left: 0; right: 0; padding: 5px 6px 5px 10px; border-bottom: 1px solid var(--border); display: flex; flex-direction: column; justify-content: center; gap: 2px; overflow: hidden; }
  .name { width: 100%; padding: 0; border: 0; background: none; text-align: left; font-size: 12px; font-weight: 600; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  input.name { background: var(--bg-sunken); border-radius: 3px; padding: 0 4px; }
  .switches { display: flex; align-items: center; gap: 1px; margin-left: -5px; }
  .switches button { width: 23px; height: 20px; display: grid; place-items: center; border: 0; border-radius: 6px; background: none; color: var(--text-3); }
  .switches button:hover { color: var(--text); background: var(--surface-3); }
  .switches button.off { color: var(--danger); }
  .switches button.lit { color: var(--warn); }
  .switches input { flex: 1; min-width: 0; margin: 0 4px; }
  .switches .dots { margin-left: auto; }
  .area { position: relative; flex: 1; min-width: 0; overflow: hidden; }
  canvas { position: absolute; inset: 0; width: 100%; height: 100%; touch-action: none; }
  .playhead { position: absolute; top: 0; bottom: 0; left: 0; width: 1px; background: #fff; pointer-events: none; }
  .playhead i { position: absolute; top: 14px; left: -5px; width: 11px; height: 14px; background: #fff; clip-path: polygon(0 0, 100% 0, 100% 55%, 50% 100%, 0 55%); }
  .playhead.hidden { display: none; }
  .landing { position: absolute; width: 2px; background: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); pointer-events: none; }
  .hint { position: absolute; inset: 30px 0 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 4px; color: var(--text-3); pointer-events: none; }
  .hint b { color: var(--text-2); font-size: 14px; }
</style>

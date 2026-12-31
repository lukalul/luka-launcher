// The export plan: every layer's numbers for every frame, the files they come from, and the sound.
import type { Clip, Media, Project } from "./types";
import { end, heard, lengthOf, loudness, overlaps, played, ROW, slowest, srcEnd, stacked, T, UV, write } from "./frame";
import { call } from "./bridge";
import { drawText } from "./text";
import { gameLook } from "./people";

export interface ExportOptions {
  out: string;
  codec: string;
  quality: number;
  maxMb: number;
  /** Recordings are drawn this many times bigger and shrunk, for smooth edges. */
  scale?: number;
  from: number;
  to: number;
  /** size of the video, when not the project's */
  height?: number;
  fps?: number;
  draft?: boolean;
}

interface Source {
  kind: string;
  path?: string;
  start?: number;
  end?: number;
  speed?: number;
  width?: number;
  height?: number;
  look?: Record<string, string>;
  color?: number[];
}

function base64(a: Float32Array): string {
  const bytes = new Uint8Array(a.buffer, a.byteOffset, a.byteLength);
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

/** Above this many frames a second the numbers are written for every second, third... frame, and the exporter fills in the time between. */
const ROWS = 1000;

const even = (n: number) => Math.max(2, Math.round(n / 2) * 2);

export async function buildPlan(project: Project, o: ExportOptions) {
  const scale = (o.height ?? project.height) / project.height;
  const width = even(project.width * scale), height = even(project.height * scale), fps = o.fps ?? project.fps;
  const p: Project = { ...project, width, height, fps };
  const to = Math.min(o.to, lengthOf(p));
  const frames = Math.max(0, Math.round((to - o.from) * fps));
  const over = overlaps(p);
  const media = new Map(p.media.map((m) => [m.id, m]));
  const sources: Source[] = [];
  const layers: { source: number; first: number; count: number; rows: string; every: number; step: number }[] = [];

  for (const c of stacked(p)) {
    const first = Math.max(0, Math.ceil((c.start - o.from) * fps - 1e-6));
    const last = Math.min(frames, Math.ceil((end(c) - o.from) * fps - 1e-6));
    const count = last - first;
    if (count <= 0) continue;
    const m = c.media ? media.get(c.media) : undefined;
    if (c.kind === "media" && !m?.picture) continue;
    const every = Math.max(1, Math.ceil(fps / ROWS)), lines = Math.ceil((count - 1) / every) + 1;
    const at = (i: number) => Math.min(i * every, count - 1);
    const rows = new Float32Array(lines * ROW);
    for (let i = 0; i < lines; i++) write(p, c, over.get(c.id)!, (first + at(i)) / fps + o.from - c.start, m, rows, i * ROW);
    // the largest this picture gets, in frame heights
    let big = 0;
    const frame = width / height;
    for (let i = 0; i < lines; i++) big = Math.max(big, 1 / Math.hypot(rows[i * ROW + UV + 3] / frame, rows[i * ROW + UV + 4]));
    let same = count > 1;
    const step = count > 1 ? (rows[ROW + T] - rows[T]) / at(1) : 0;
    for (let i = 1; same && i < lines; i++) {
      if (Math.abs(rows[i * ROW + T] - rows[T] - step * at(i)) > 0.002) same = false;
      for (let k = 1; same && k < ROW; k++) if (rows[i * ROW + k] !== rows[k]) same = false;
    }
    const exact = same ? (played(c, (first + count - 1) / fps + o.from - c.start) - played(c, first / fps + o.from - c.start)) / (count - 1) : 0;
    layers.push({ source: sources.length, first, count, rows: base64(same ? rows.slice(0, ROW) : rows), every, step: exact });
    sources.push(await source(p, c, m, big, first / fps + o.from - c.start, (last - 1) / fps + o.from - c.start));
  }

  const on = heard(p, "audio");
  const sounds = [];
  for (const c of p.events) {
    const m = c.media ? media.get(c.media) : undefined;
    if (!on.has(c.track) || !m?.audio) continue;
    const a = Math.max(c.start, o.from), b = Math.min(end(c), to);
    if (b - a < 0.005) continue;
    const lo = a - c.start, dur = b - a, ov = over.get(c.id)!, track = p.tracks.find((t) => t.id === c.track);
    // loudness every 10 ms where it changes, else just the ends
    const gain: [number, number][] = [];
    const moves = (t: number) => t <= Math.max(ov.before, c.fadeIn) + 0.02 || t >= c.dur - Math.max(ov.after, c.fadeOut) - 0.02;
    for (let t = 0; t <= dur; t += 0.01) if (t === 0 || moves(t + lo)) gain.push([t, loudness(p, c, ov, track, t + lo)]);
    gain.push([dur, loudness(p, c, ov, track, Math.min(lo + dur, c.dur))]);
    const warp: [number, number][] = [];
    if (c.ramp && c.ramp.length > 1) for (let t = 0; t <= dur + 0.0161; t += 1 / 60) warp.push([t, c.in + played(c, Math.min(c.dur, t + lo))]);
    const from = c.in + played(c, lo);
    sounds.push({ source: sources.length, at: a - o.from, dur, from, speed: c.speed, warp, gain });
    // the same stretch the picture uses, so the recording is encoded once for both
    const twin = p.events.find((e) => e.id !== c.id && e.link && e.link === c.link && e.media === c.media);
    sources.push(m.kind === "replay"
      ? { kind: "replay", path: m.path, start: from, end: Math.min(m.duration, c.in + played(c, lo + dur) + 0.05), speed: rate(twin ?? c), look: gameLook(twin ?? c), width: 2, height: 2 }
      : { kind: m.picture ? "video" : "audio", path: m.path });
  }
  return { out: o.out, width, height, fps, frames, quality: o.quality, codec: o.codec, maxMb: o.maxMb, subframes: p.blur.frames, shutter: p.blur.amount, scale: o.scale ?? 1, draft: !!o.draft, sources, layers, sounds };
}

/** Recordings are encoded at the speed of their slowest part: real slow motion, no repeated pictures. */
const rate = (c: Clip) => Math.round(Math.min(4, Math.max(0.05, slowest(c))) * 1000) / 1000;

async function source(p: Project, c: Clip, m: Media | undefined, big: number, from: number, until: number): Promise<Source> {
  if (c.kind === "solid") {
    const n = parseInt((c.color ?? "#000000").slice(1), 16);
    return { kind: "solid", color: [(n >> 16) & 255, (n >> 8) & 255, n & 255] };
  }
  if (c.kind === "text") {
    const path = await call<string>("picture", { png: drawText(p, c).toDataURL("image/png") });
    return { kind: "image", path, width: p.width, height: p.height };
  }
  const own = m!.width / m!.height;
  let h = p.height * big;
  if (m!.kind === "replay") {
    // recordings have no size of their own: a zoomed one is drawn larger, so it stays sharp
    const share = p.width / p.height / own;
    const base = p.height * (c.fit === "fill" ? Math.max(share, 1) : Math.min(share, 1));
    const step = h <= base * 1.35 ? 1 : h <= base * 2 ? 1.5 : 2;
    h = Math.min(2160, base * step);
    if (h * own > 3840) h = 3840 / own;
    return { kind: "replay", path: m!.path, start: c.in + played(c, from), end: Math.min(m!.duration, c.in + played(c, until) + 0.05), speed: rate(c), look: gameLook(c), width: even(h * own), height: even(h) };
  }
  h = Math.min(h, m!.height);
  return { kind: m!.kind, path: m!.path, start: c.in, end: srcEnd(c), speed: slowest(c), width: even(h * own), height: even(h) };
}

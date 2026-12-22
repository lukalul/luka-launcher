// What every frame looks like, as numbers. The preview's shader and the export (src-tauri/src/editor/render.rs) both
// draw exactly from these rows, so the finished video is what the preview showed.
import type { Clip, Fx, Key, Media, Project, Prop, Track } from "./types";
import { defaults } from "./fx";

export const ROW = 28;
export const T = 0, UV = 1, OPACITY = 7, COLOR = 8, SPLIT = 20, BLUR = 21, PIXELATE = 22, VIGNETTE = 23, MASK = 24, MASK_AT = 25, BLEND = 26;

export const end = (c: Clip) => c.start + c.dur;
export const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));
export const smooth = (p: number) => { p = clamp(p, 0, 1); return p * p * (3 - 2 * p); };

// ---------------------------------------------------------------- speed

/** Source seconds that have passed after `t` seconds of the clip. */
export function played(c: Clip, t: number): number {
  const r = c.ramp;
  if (!r || r.length < 2) return t * c.speed;
  let sum = 0;
  for (let i = 0; i + 1 < r.length; i++) {
    const a = r[i].t * c.dur, b = r[i + 1].t * c.dur;
    if (i === 0 && t < a) return t * r[0].v;
    if (i === 0) sum += a * r[0].v;
    if (b <= a) continue;
    const x = Math.min(t, b) - a;
    if (x <= 0) return sum;
    sum += x * (r[i].v + ((r[i + 1].v - r[i].v) * x) / (b - a) / 2);
  }
  const l = r[r.length - 1];
  if (t > l.t * c.dur) sum += (t - l.t * c.dur) * l.v;
  return sum;
}

export function speedAt(c: Clip, t: number): number {
  const r = c.ramp;
  if (!r || r.length < 2) return c.speed;
  const p = clamp(t / c.dur, 0, 1);
  const i = r.findIndex((k) => k.t >= p);
  if (i < 0) return r[r.length - 1].v;
  if (i === 0) return r[0].v;
  return r[i - 1].v + ((r[i].v - r[i - 1].v) * (p - r[i - 1].t)) / Math.max(1e-6, r[i].t - r[i - 1].t);
}

export const slowest = (c: Clip) => (c.ramp && c.ramp.length > 1 ? Math.min(...c.ramp.map((k) => k.v)) : c.speed);
export const srcAt = (c: Clip, t: number) => c.in + played(c, clamp(t, 0, c.dur));
export const srcEnd = (c: Clip) => c.in + played(c, c.dur);

/** The clip time at which a source moment shows, or null when it is not in the clip. */
export function whenOf(c: Clip, src: number): number | null {
  if (src < c.in - 1e-6 || src > srcEnd(c) + 1e-6) return null;
  if (!c.ramp || c.ramp.length < 2) return (src - c.in) / c.speed;
  let a = 0, b = c.dur;
  for (let i = 0; i < 40; i++) {
    const m = (a + b) / 2;
    if (srcAt(c, m) < src) a = m; else b = m;
  }
  return (a + b) / 2;
}

/**
 * Leaves only the part from `a` to `b` (seconds in the clip; outside of it grows the clip). What stays plays exactly as
 * before: the source, the speed ramp and the keyframes keep their moments.
 */
export function crop(c: Clip, a: number, b: number) {
  const r = c.ramp && c.ramp.length > 1 ? c.ramp : undefined, dur = Math.max(0.001, b - a), old = c.dur;
  if (c.kind === "media") c.in = a >= 0 ? c.in + played(c, a) : c.in + a * (r?.[0].v ?? c.speed);
  if (r) {
    const inside = r.map((k) => ({ t: (k.t * old - a) / dur, v: k.v })).filter((k) => k.t > 1e-6 && k.t < 1 - 1e-6);
    c.ramp = [{ t: 0, v: speedAt(c, a) }, ...inside, { t: 1, v: speedAt(c, b) }];
  }
  for (const keys of Object.values(c.keys ?? {})) for (const k of keys) k.t -= a;
  c.start += a;
  c.dur = dur;
}

// ---------------------------------------------------------------- keyframes

export function keyed(keys: Key[] | undefined, t: number, base: number): number {
  if (!keys || !keys.length) return base;
  if (t <= keys[0].t) return keys[0].v;
  for (let i = 1; i < keys.length; i++) {
    if (t < keys[i].t) {
      const a = keys[i - 1], b = keys[i];
      let p = (t - a.t) / Math.max(1e-6, b.t - a.t);
      if (a.ease === "hold") return a.v;
      if (a.ease === "smooth") p = smooth(p);
      return a.v + (b.v - a.v) * p;
    }
  }
  return keys[keys.length - 1].v;
}

export const valueAt = (c: Clip, p: Prop, t: number) => keyed(c.keys?.[p], t, c[p]);

// ---------------------------------------------------------------- neighbours on a track

export interface Overlap {
  /** seconds this clip shares with the one before it on its track */
  before: number;
  after: number;
  /** transition style with the next clip */
  next: string;
}

/** Overlaps of every clip with its neighbours on the same track: those become transitions by themselves. */
export function overlaps(p: Project): Map<string, Overlap> {
  const out = new Map<string, Overlap>();
  for (const track of p.tracks) {
    const list = p.events.filter((e) => e.track === track.id).sort((a, b) => a.start - b.start || end(a) - end(b));
    for (const c of list) out.set(c.id, { before: 0, after: 0, next: "fade" });
    for (let i = 1; i < list.length; i++) {
      const a = list[i - 1], b = list[i];
      const o = Math.min(end(a), end(b)) - b.start;
      if (o > 0.0005) {
        out.get(b.id)!.before = o;
        const x = out.get(a.id)!;
        x.after = o;
        x.next = b.trans;
      }
    }
  }
  return out;
}

// ---------------------------------------------------------------- one clip at one moment

interface Look {
  x: number; y: number; scale: number; rot: number; opacity: number;
  /** 3x4 color matrix */
  m: number[];
  split: number; blur: number; cells: number; vignette: number;
  mask: number; maskAt: number;
}

const SAME = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0];

/** b after a. */
function then(a: number[], b: number[]): number[] {
  const o = new Array(12);
  for (let r = 0; r < 3; r++) {
    for (let k = 0; k < 4; k++) {
      o[r * 4 + k] = b[r * 4] * a[k] + b[r * 4 + 1] * a[4 + k] + b[r * 4 + 2] * a[8 + k] + (k === 3 ? b[r * 4 + 3] : 0);
    }
  }
  return o;
}

const mul = (k: number, add = 0) => [k, 0, 0, add, 0, k, 0, add, 0, 0, k, add];
const toward = (white: number) => mul(1 - white, white);

function colorOf(p: Record<string, number>): number[] {
  const s = p.sat, [lr, lg, lb] = [0.2126 * (1 - s), 0.7152 * (1 - s), 0.0722 * (1 - s)];
  let m = [lr + s, lg, lb, 0, lr, lg + s, lb, 0, lr, lg, lb + s, 0];
  const w = p.warm, t = p.tint;
  m = then(m, [1 + 0.16 * w + 0.05 * t, 0, 0, 0, 0, 1 + 0.02 * w - 0.08 * t, 0, 0, 0, 0, 1 - 0.18 * w + 0.05 * t, 0]);
  m = then(m, mul(p.contrast, 0.5 - 0.5 * p.contrast + p.bright));
  return then(m, mul(1 - p.fade, p.fade));
}

const noise = (n: number) => { const s = Math.sin(n * 127.1 + 311.7) * 43758.5453; return (s - Math.floor(s)) * 2 - 1; };
function wander(t: number, seed: number): number {
  const i = Math.floor(t), f = smooth(t - i);
  return noise(i + seed * 57) * (1 - f) + noise(i + 1 + seed * 57) * f;
}

/** Moments in this clip (clip seconds) when its hit effects happen. */
export function hitTimes(p: Project, c: Clip, at: string | undefined, media?: Media): number[] {
  if (at === "kills") return (media?.kills ?? []).map((k) => whenOf(c, k.t)).filter((t): t is number => t !== null);
  if (at === "markers") return p.markers.map((m) => m.t - c.start).filter((t) => t >= -0.001 && t < c.dur);
  return [0];
}

/** 1 at the hit, gone after `len` seconds. */
function envelope(hits: number[], t: number, len: number, always: boolean): number {
  if (always) return 1;
  let best = 0;
  for (const h of hits) {
    const d = t - h;
    if (d >= -0.0005 && d < len) best = Math.max(best, (1 - Math.max(0, d) / len) ** 2);
  }
  return best;
}

function applyFx(l: Look, fx: Fx, c: Clip, t: number, hits: number[]) {
  const p = { ...defaults(fx.type), ...fx.p };
  const e = envelope(hits, t, p.len ?? 1, fx.at === "always");
  switch (fx.type) {
    case "color": l.m = then(l.m, colorOf(p)); break;
    case "punch": l.scale *= 1 + p.amount * e; break;
    case "shake": {
      const k = p.amount * e * 0.06, s = t * p.speed;
      l.x += wander(s, 1) * k;
      l.y += wander(s, 2) * k * 1.4;
      l.rot += wander(s, 3) * k * 40;
      l.scale *= 1 + k * 1.6; // no black edges while it shakes
      break;
    }
    case "flash": l.m = then(l.m, toward(p.amount * e)); break;
    case "split": l.split += p.amount * e * 0.03; break;
    case "drift": l.scale *= p.amount >= 0 ? 1 + (p.amount * t) / Math.max(0.01, c.dur) : 1 - p.amount * (1 - t / Math.max(0.01, c.dur)); break;
    case "blur": l.blur += p.amount * 0.08; break;
    case "vignette": l.vignette = Math.max(l.vignette, p.amount); break;
    case "pixels": l.cells = p.cells; break;
  }
}

/** One side of a transition at p (0..1). */
function applyTransition(l: Look, id: string, p: number, coming: boolean, seed: number) {
  const e = smooth(p);
  switch (id) {
    case "black":
      if (coming) { l.m = then(l.m, mul(clamp(p * 2 - 1, 0, 1))); l.opacity *= p < 0.5 ? 0 : 1; } else l.m = then(l.m, mul(clamp(1 - p * 2, 0, 1)));
      return;
    case "white":
      if (coming) { l.m = then(l.m, toward(clamp(2 - p * 2, 0, 1) ** 2)); l.opacity *= p < 0.5 ? 0 : 1; } else l.m = then(l.m, toward(clamp(p * 2, 0, 1) ** 2));
      return;
    case "zoom":
      if (coming) { l.scale *= 0.55 + 0.45 * e; l.opacity *= smooth((p - 0.3) / 0.4); l.blur += (1 - e) * 0.02; } else { l.scale *= 1 + e * 1.2; l.blur += e * 0.03; }
      return;
    case "push": l.x += coming ? 1 - e : -e; return;
    case "slide": if (coming) l.x += 1 - e; return;
    case "spin":
      l.rot += coming ? (1 - e) * -90 : e * 90;
      l.scale *= 1 + 0.9 * Math.sin(Math.PI * clamp(p, 0, 1));
      l.blur += Math.sin(Math.PI * clamp(p, 0, 1)) * 0.02;
      if (coming) l.opacity *= smooth((p - 0.35) / 0.3);
      return;
    case "blur": l.blur += Math.sin(Math.PI * clamp(p, 0, 1)) * 0.05; if (coming) l.opacity *= e; return;
    case "glitch": {
      const k = Math.sin(Math.PI * clamp(p, 0, 1)), n = Math.floor(p * 9) + seed;
      l.split += k * 0.03 * noise(n + 1);
      l.x += k * 0.05 * noise(n + 2);
      l.y += k * 0.02 * noise(n + 3);
      if (noise(n + 5) > 0.55) l.cells = 60;
      if (coming) l.opacity *= p + noise(n + 4) * 0.25 * k > 0.5 ? 1 : 0;
      return;
    }
    case "wipe-right": case "wipe-left": case "wipe-down": case "wipe-up": case "circle": case "diagonal": case "blinds":
      if (coming) { l.mask = { "wipe-right": 1, "wipe-left": 2, "wipe-down": 3, "wipe-up": 4, circle: 5, diagonal: 6, blinds: 7 }[id]; l.maskAt = p; }
      return;
    default:
      if (coming) l.opacity *= p;
  }
}

/** Text and picture animations: k is 0 when it has not appeared yet and 1 when it is in place. */
function applyAnim(l: Look, id: string, k: number) {
  if (k >= 1 || id === "none") return;
  const e = 1 - (1 - clamp(k, 0, 1)) ** 3;
  if (id === "pop") {
    const s = 1.9, q = clamp(k, 0, 1) - 1;
    l.scale *= Math.max(0.001, 1 + (s + 1) * q ** 3 + s * q ** 2);
    l.opacity *= clamp(k * 3, 0, 1);
    return;
  }
  l.opacity *= e;
  if (id === "up") l.y += (1 - e) * 0.12;
  if (id === "down") l.y -= (1 - e) * 0.12;
  if (id === "left") l.x += (1 - e) * 0.12;
  if (id === "right") l.x -= (1 - e) * 0.12;
  if (id === "zoom") l.scale *= 0.4 + 0.6 * e;
  if (id === "blur") l.blur += (1 - e) * 0.06;
}

export function write(p: Project, c: Clip, o: Overlap, t: number, media: Media | undefined, out: Float32Array, at = 0): void {
  const l: Look = {
    x: valueAt(c, "x", t), y: valueAt(c, "y", t), scale: valueAt(c, "scale", t), rot: valueAt(c, "rot", t), opacity: valueAt(c, "opacity", t),
    m: SAME, split: 0, blur: 0, cells: 0, vignette: 0, mask: 0, maskAt: 0,
  };
  for (const fx of c.fx) if (fx.on) applyFx(l, fx, c, t, hitTimes(p, c, fx.at, media));
  applyAnim(l, c.animIn, t / Math.max(0.01, c.animLen));
  applyAnim(l, c.animOut, (c.dur - t) / Math.max(0.01, c.animLen));
  if (o.before > 0 && t < o.before) applyTransition(l, c.trans, t / o.before, true, 1);
  else if (c.fadeIn > 0 && t < c.fadeIn) l.opacity *= smooth(t / c.fadeIn);
  if (o.after > 0 && t > c.dur - o.after) applyTransition(l, o.next, (t - (c.dur - o.after)) / o.after, false, 1);
  else if (o.after === 0 && c.fadeOut > 0 && t > c.dur - c.fadeOut) l.opacity *= smooth((c.dur - t) / c.fadeOut);

  const frame = p.width / p.height;
  const own = c.kind === "media" && media ? media.width / Math.max(1, media.height) : frame;
  const k = (c.fit === "fill" ? Math.max(frame / own, 1) : Math.min(frame / own, 1)) * Math.max(0.0001, l.scale);
  const w = own * k, h = k, r = (l.rot * Math.PI) / 180, cos = Math.cos(r), sin = Math.sin(r);
  const side = c.flip ? -1 : 1;
  const a = (frame * cos) / w, b = sin / w, d = (-frame * sin) / h, e = cos / h;
  out[at + T] = srcAt(c, t);
  out[at + UV] = a * side;
  out[at + UV + 1] = b * side;
  out[at + UV + 2] = 0.5 - side * (a * (0.5 + l.x) + b * (0.5 + l.y));
  out[at + UV + 3] = d;
  out[at + UV + 4] = e;
  out[at + UV + 5] = 0.5 - (d * (0.5 + l.x) + e * (0.5 + l.y));
  out[at + OPACITY] = clamp(l.opacity, 0, 1);
  for (let i = 0; i < 12; i++) out[at + COLOR + i] = l.m[i];
  out[at + SPLIT] = l.split;
  out[at + BLUR] = l.blur;
  out[at + PIXELATE] = l.cells;
  out[at + VIGNETTE] = l.vignette;
  out[at + MASK] = l.mask;
  out[at + MASK_AT] = l.maskAt;
  out[at + BLEND] = c.blend;
  out[at + 27] = 0;
}

// ---------------------------------------------------------------- the whole picture

/** Tracks whose pictures (or sound) are on: mute wins, then solo. */
export function heard(p: Project, kind: "video" | "audio"): Set<string> {
  const list = p.tracks.filter((t) => t.kind === kind);
  const solo = list.some((t) => t.solo);
  return new Set(list.filter((t) => !t.mute && (!solo || t.solo)).map((t) => t.id));
}

/** Clips with a picture, lowest first: the top track of the list is on top; a later clip is over an earlier one. */
export function stacked(p: Project): Clip[] {
  const on = heard(p, "video");
  const depth = new Map(p.tracks.map((t, i) => [t.id, p.tracks.length - i]));
  return p.events.filter((e) => on.has(e.track)).sort((a, b) => depth.get(a.track)! - depth.get(b.track)! || a.start - b.start);
}

export const lengthOf = (p: Project) => p.events.reduce((m, e) => Math.max(m, end(e)), 0);

/** Loudness of a sound clip at a moment, with its fades and crossfades. */
export function loudness(p: Project, c: Clip, o: Overlap, track: Track | undefined, t: number): number {
  let g = c.gain * (track?.gain ?? 1) * p.gain;
  // equal power where two clips cross, so the middle is not quieter
  if (o.before > 0 && t < o.before) g *= Math.sin((clamp(t / o.before, 0, 1) * Math.PI) / 2);
  else if (c.fadeIn > 0 && t < c.fadeIn) g *= smooth(t / c.fadeIn);
  if (o.after > 0 && t > c.dur - o.after) g *= Math.cos((clamp((t - (c.dur - o.after)) / o.after, 0, 1) * Math.PI) / 2);
  else if (o.after === 0 && c.fadeOut > 0 && t > c.dur - c.fadeOut) g *= smooth((c.dur - t) / c.fadeOut);
  return g;
}

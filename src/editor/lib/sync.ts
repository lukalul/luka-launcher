// "Sync hits to the beat": moves what every gameplay clip shows so that its hits land on beats of the song. A clip keeps
// its place and length where its file has enough to show; a clip that runs out ends a little sooner and what comes after
// it follows, so there is never a black gap. With `stretch` the parts between hits also play a little faster or slower.
import type { Clip, Project } from "./types";
import { end, played, srcEnd, whenOf } from "./frame";

export interface Hit {
  /** source seconds */
  t: number;
  /** how much it counts: a kill 3, a hit 1, a sound less */
  s: number;
}

export interface SyncOptions {
  /** only these clips; empty = all gameplay */
  only: string[];
  stretch: boolean;
}

export interface SyncResult {
  /** clips with hits that were set to the beat */
  clips: number;
  hits: number;
  onBeat: number;
  /** clips without a hit in them */
  empty: number;
  /** clips with hits but no beat in reach */
  missed: number;
}

/** A hit this close to a beat is on it (seconds): one frame at 60 a second. */
export const NEAR = 0.017;
/** The most the speed changes with `stretch`. */
export const LIMIT = 0.12;

interface Fit {
  in: number;
  dur: number;
  ramp?: { t: number; v: number }[];
  score: number;
}

/** The distance from `t` to the nearest beat. */
export function offBeat(beats: number[], t: number): number {
  let a = 0, b = beats.length - 1;
  while (b - a > 1) { const m = (a + b) >> 1; if (beats[m] <= t) a = m; else b = m; }
  return Math.min(Math.abs(t - (beats[a] ?? Infinity)), Math.abs(t - (beats[b] ?? Infinity)));
}

/** The longest this clip can be from its `in`, with its file ending at `last`. */
function room(c: Clip, last: number): number {
  if (srcEnd(c) <= last + 1e-6) return c.dur;
  return Math.max(0, whenOf(c, last) ?? 0);
}

/** Hits this clip shows, as timeline seconds. */
export function shown(c: Clip, hits: Hit[]): { at: number; s: number }[] {
  return hits.map((h) => ({ at: whenOf(c, h.t), s: h.s })).filter((h) => h.at !== null).map((h) => ({ at: c.start + h.at!, s: h.s }));
}

const total = (list: { s: number }[]) => list.reduce((n, h) => n + h.s, 0);

/** Every way to put one hit on one beat by moving the source, and how good the clip is then. */
function move(c: Clip, hits: Hit[], beats: number[], step: number, last: number): Fit | null {
  const all = played(c, c.dur), reach = step * 2 * Math.max(1, c.speed);
  const around = hits.filter((h) => h.t > c.in - reach && h.t < c.in + all + reach), before = total(shown(c, around));
  let best: Fit | null = null;
  for (const b of beats) {
    if (b < c.start - 1e-6 || b > end(c) - 0.03) continue;
    const src = played(c, b - c.start);
    for (const h of around) {
      const start = h.t - src, shift = Math.abs(start - c.in) / Math.max(0.05, c.speed);
      if (start < -1e-6 || shift > step * 1.05) continue;
      const t = { ...c, in: Math.max(0, start) };
      t.dur = room(t, last);
      // running out is fine at the end, not before the hit or for most of the clip
      if (t.dur < Math.min(c.dur, Math.max(0.3, c.dur * 0.5)) || c.start + t.dur < b + 0.03) continue;
      const list = shown(t, around), on = list.filter((x) => offBeat(beats, x.at) <= NEAR);
      const score = total(on) - 0.5 * Math.max(0, before - total(list)) - (0.3 * shift) / step - (0.5 * (c.dur - t.dur)) / step - 5 * on.reduce((n, x) => n + offBeat(beats, x.at), 0);
      if (!best || score > best.score + 1e-9) best = { in: t.in, dur: t.dur, score };
    }
  }
  return best;
}

/** Hits put on beats one after another; the speed between two of them changes by at most LIMIT. */
function stretch(c: Clip, hits: Hit[], beats: number[], step: number, last: number): Fit | null {
  if (c.ramp && c.ramp.length > 1) return null; // a ramp somebody drew stays as it is
  const v = c.speed, inside = hits.filter((h) => h.t > c.in - step * v && h.t < c.in + (c.dur + step) * v);
  interface At { t: number; b: number; score: number; from: At | null }
  const all: At[] = [];
  let best: At | null = null, bestScore = 0;
  const first = beats.filter((b) => b >= c.start - 1e-6 && b <= end(c) - 0.03);
  for (const h of inside) {
    const usual = c.start + (h.t - c.in) / v;
    for (const b of first) {
      const off = Math.abs(b - usual) / step;
      if (off > 1.05) continue;
      const own = h.s - 0.15 * off;
      let at: At | null = null;
      const lead = h.t - (b - c.start) * v;
      if (lead >= -1e-6) at = { t: h.t, b, score: own - 0.15 * off, from: null };
      // the hits before it, nearest first: far ones are always reached through others
      for (let i = all.length - 1, n = 0; i >= 0 && n < 60; i--, n++) {
        const p = all[i];
        if (p.t >= h.t - 1e-6 || p.b >= b - 1e-6) continue;
        const r = (h.t - p.t) / (b - p.b) / v - 1;
        if (Math.abs(r) > LIMIT) continue;
        const score = p.score + own - (0.25 * Math.abs(r)) / LIMIT;
        if (!at || score > at.score) at = { t: h.t, b, score, from: p };
      }
      if (!at) continue;
      all.push(at);
      // what the file still has after this hit
      const dur = Math.min(c.dur, b - c.start + (last - h.t) / v);
      if (dur < Math.min(c.dur, Math.max(0.3, c.dur * 0.5)) || c.start + dur < b + 0.03) continue;
      const score = at.score - (0.5 * (c.dur - dur)) / step;
      if (!best || score > bestScore) { best = at; bestScore = score; }
    }
  }
  if (!best) return null;
  const points: { t: number; b: number }[] = [];
  for (let p: At | null = best; p; p = p.from) points.unshift(p);
  const start = Math.max(0, points[0].t - (points[0].b - c.start) * v);
  const dur = Math.min(c.dur, best.b - c.start + (last - best.t) / v);
  if (points.length === 1) return { in: start, dur, score: bestScore };
  // even speed between two hits, a step at every hit
  const E = 1e-6, ramp = [{ t: 0, v }];
  let speed = v;
  const turn = (b: number, next: number) => {
    const t = (b - c.start) / dur;
    if (Math.abs(next - speed) < 1e-9) return;
    if (t <= E) ramp[0].v = next;
    else ramp.push({ t: Math.max(ramp[ramp.length - 1].t, t - E), v: speed }, { t, v: next });
    speed = next;
  };
  for (let i = 1; i < points.length; i++) turn(points[i - 1].b, (points[i].t - points[i - 1].t) / (points[i].b - points[i - 1].b));
  turn(best.b, v);
  ramp.push({ t: 1, v: speed });
  return { in: start, dur, ramp, score: bestScore };
}

/**
 * Changes `p`. `beats`: timeline seconds, in order; `hits`: per media, in order. Songs, texts and locked tracks keep
 * their clips; texts over a clip that moved move along.
 */
export function syncHits(p: Project, beats: number[], hits: Map<string, Hit[]>, o: SyncOptions): SyncResult {
  const out: SyncResult = { clips: 0, hits: 0, onBeat: 0, empty: 0, missed: 0 };
  const media = new Map(p.media.map((m) => [m.id, m]));
  const gameplay = (c: Clip) => c.kind === "media" && ["replay", "video"].includes(media.get(c.media ?? "")?.kind ?? "");
  const track = new Map(p.tracks.map((t) => [t.id, t]));
  const gaps = beats.slice(1).map((b, i) => b - beats[i]).sort((a, b) => a - b);
  const step = gaps[gaps.length >> 1] ?? 0.5;
  const done = new Set<string>(), partners = new Set<string>();
  const moved: { from: number; to: number; by: number; track: string }[] = [];

  for (const t of p.tracks) {
    if (t.kind !== "video" || t.lock) continue;
    const list = p.events.filter((e) => e.track === t.id && gameplay(e)).sort((a, b) => a.start - b.start);
    let oldEnd = -1, newEnd = -1;
    for (const c of list) {
      const was = { ...c }, [a, b] = [c.start, end(c)];
      // the sound of the clip and whatever else is linked to it and shows the same file
      const with_ = p.events.filter((e) => e !== c && c.link && e.link === c.link && e.media === c.media && !track.get(e.track)?.lock);
      // what touched or crossed over into the clip before it still does
      if (oldEnd >= 0 && a <= oldEnd + 0.02) c.start = Math.max(0, a - (oldEnd - newEnd));
      oldEnd = Math.max(oldEnd, b);
      const list = hits.get(c.media!) ?? [], last = media.get(c.media!)!.duration;
      if (!o.only.length || o.only.includes(c.id)) {
        if (!shown(was, list).length) out.empty++;
        else {
          const plain = move(c, list, beats, step, last);
          const fit = (o.stretch && with_.every((e) => Math.abs(e.start - a) < 1e-3 && Math.abs(e.dur - was.dur) < 1e-3) && stretch(c, list, beats, step, last)) || plain;
          if (fit) {
            c.in = fit.in;
            c.dur = fit.dur;
            if (fit.ramp) c.ramp = fit.ramp;
            const now = shown(c, list);
            out.clips++;
            out.hits += now.length;
            out.onBeat += now.filter((h) => offBeat(beats, h.at) <= NEAR).length;
          } else out.missed++;
        }
      }
      newEnd = Math.max(newEnd, end(c));
      for (const e of with_) {
        partners.add(e.id);
        const same = Math.abs(e.start - a) < 1e-3 && Math.abs(e.dur - was.dur) < 1e-3;
        if (same) { e.in = c.in; e.ramp = c.ramp && structuredClone(c.ramp); e.dur = c.dur; e.start = c.start; if (!e.ramp) delete e.ramp; }
        else {
          // begins before or after its picture: goes the same way through the file
          e.start = Math.max(0, e.start + c.start - a);
          e.in = Math.max(0, e.in + c.in - was.in);
          e.dur = room(e, last);
        }
        e.fadeOut = Math.min(e.fadeOut, e.dur);
      }
      c.fadeOut = Math.min(c.fadeOut, c.dur);
      done.add(c.id);
      if (Math.abs(c.start - a) > 1e-6) moved.push({ from: a, to: b, by: c.start - a, track: t.id });
    }
  }
  // texts and pictures laid over a clip stay over the same moment of the edit
  for (const e of p.events) {
    if (done.has(e.id) || partners.has(e.id) || track.get(e.track)?.lock || media.get(e.media ?? "")?.kind === "audio") continue;
    const under = moved.find((m) => e.start >= m.from - 1e-3 && e.start < m.to - 1e-3);
    if (under) e.start = Math.max(0, e.start + under.by);
  }
  return out;
}

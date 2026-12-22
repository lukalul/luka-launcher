// "Montage from kills": finds the kills in the chosen recordings and builds an edit out of them. With a song every
// cut and every kill lands on a beat.
import { newClip, newId, TEXT, type Clip, type Media, type Project } from "./types";
import { defaults } from "./fx";
import { played } from "./frame";

export interface MontageOptions {
  style: "clean" | "velocity" | "hype";
  /** seconds to show before and after a kill when there is no song */
  before: number;
  after: number;
  /** beats per clip with a song */
  beats: number;
  songFrom: number;
  bestLast: boolean;
  title: string;
  gameSound: number;
}

interface Moment {
  media: Media;
  /** the kills in it, source seconds */
  kills: number[];
}

/** Kills close to each other in one recording belong together. */
export function moments(list: Media[], near: number): Moment[] {
  const out: Moment[] = [];
  for (const media of list) {
    let last: Moment | null = null;
    for (const k of [...media.kills].sort((a, b) => a.t - b.t)) {
      if (last && k.t - last.kills[last.kills.length - 1] <= near) last.kills.push(k.t);
      else out.push((last = { media, kills: [k.t] }));
    }
  }
  return out;
}

const RAMP = [
  { t: 0, v: 1.7 },
  { t: 0.42, v: 1.7 },
  { t: 0.52, v: 0.4 },
  { t: 0.68, v: 0.4 },
  { t: 0.84, v: 1.3 },
  { t: 1, v: 1.3 },
];

export function montage(p: Project, list: Media[], o: MontageOptions, song?: { media: Media; beats: number[] }): { clips: Clip[]; made: number; beats: number[] } {
  const found = moments(list, song ? 2 : o.before + o.after);
  if (o.bestLast) found.sort((a, b) => a.kills.length - b.kills.length);
  const video = p.tracks.filter((t) => t.kind === "video").at(-1)!;
  const texts = p.tracks.find((t) => t.kind === "video" && t.id !== video.id) ?? video;
  const sounds = p.tracks.filter((t) => t.kind === "audio");
  const clips: Clip[] = [];
  // the edit begins exactly on the first beat
  const heard = song ? song.beats.filter((b) => b >= o.songFrom - 0.01) : [];
  const songAt = heard[0] ?? 0, grid = heard.map((b) => b - songAt);
  let at = 0, beat = 0, made = 0;

  for (const m of found) {
    const first = m.kills[0], span = m.kills[m.kills.length - 1] - first;
    let start: number, dur: number, killAt: number;
    if (song) {
      // the last kill still needs a beat after it
      const gap = (grid[beat + 1] ?? 0) - (grid[beat] ?? 0) || 0.5;
      const lead = Math.max(1, Math.round(o.beats * 0.5));
      const beats = Math.max(o.beats, lead + Math.ceil(span / gap) + 1);
      if (grid[beat + beats] === undefined) break;
      start = grid[beat];
      dur = grid[beat + beats] - start;
      killAt = grid[beat + lead] - start;
      beat += beats;
    } else {
      start = at;
      dur = o.before + span + o.after;
      killAt = o.before;
      at += dur;
    }
    const c = newClip(video.id, { media: m.media.id, start, dur });
    if (o.style !== "clean" && span < 0.6) {
      const k = killAt / dur;
      // the slow part starts at the kill
      c.ramp = RAMP.map((r) => ({ v: r.v, t: r.t <= 0.52 ? (r.t / 0.52) * k : k + ((r.t - 0.52) / 0.48) * (1 - k) }));
    }
    c.in = first - played(c, killAt);
    if (c.in < 0) {
      // the recording starts too late for this much lead: a plain clip that still has the kill in the right place
      delete c.ramp;
      c.speed = Math.max(0.3, Math.min(1, first / killAt));
      c.in = Math.max(0, first - killAt * c.speed);
    }
    const left = m.media.duration - c.in;
    if (played(c, dur) > left) {
      delete c.ramp;
      c.speed = Math.max(0.2, Math.min(c.speed, left / dur));
      c.in = Math.max(0, first - killAt * c.speed);
      c.dur = Math.min(dur, (m.media.duration - c.in) / c.speed);
    }
    const fx = (type: string, over: Record<string, number>) => c.fx.push({ id: newId(), type, on: true, p: { ...defaults(type), ...over }, at: "kills" });
    fx("punch", { amount: o.style === "hype" ? 0.22 : 0.12 });
    if (o.style === "hype") {
      fx("shake", { amount: 0.3 });
      fx("flash", { amount: 0.35 });
      fx("split", { amount: 0.25 });
    } else if (o.style === "velocity") fx("flash", { amount: 0.22 });
    clips.push(c);
    made++;
    if (sounds[0] && o.gameSound > 0) {
      c.link = newId();
      clips.push({ ...structuredClone(c), id: newId(), track: sounds[0].id, fx: [], gain: o.gameSound, fadeIn: 0.02, fadeOut: 0.05 });
    }
  }
  const length = clips.reduce((x, c) => Math.max(x, c.start + c.dur), 0);
  if (song && made) {
    const track = sounds.at(-1);
    if (track) clips.push(newClip(track.id, { media: song.media.id, start: 0, in: songAt, dur: Math.min(length + 1.2, song.media.duration - songAt), fadeOut: 1.2 }));
  }
  if (o.title.trim() && made) {
    clips.push(newClip(texts.id === video.id ? video.id : texts.id, { kind: "text", start: 0, dur: Math.min(2.4, clips[0].dur), text: { ...TEXT, text: o.title.trim(), size: 0.16 }, animIn: "pop", animOut: "fade" }));
  }
  return { clips, made, beats: grid.filter((b) => b <= length + 0.01) };
}

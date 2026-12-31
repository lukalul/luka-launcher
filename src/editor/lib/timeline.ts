// Draws the timeline and says what is under the mouse. No state of its own: everything comes in with the view.
import type { Clip, Media, Project, Track } from "./types";
import { pointsOf } from "./keys";
import { clamp, end, hitTimes, loudness, type Overlap, speedAt, srcAt, whenOf } from "./frame";
import type { Ready } from "./store.svelte";
import { TRANSITIONS } from "./fx";

export const RULER = 30;
export const GAP = 3;
const HEAD = 17;
const EDGE = 7;

export interface View {
  zoom: number;
  scroll: number;
  /** pixels scrolled down */
  top: number;
  w: number;
  h: number;
}

export interface Scene {
  p: Project;
  view: View;
  selected: Set<string>;
  overlaps: Map<string, Overlap>;
  media: Map<string, Media>;
  ready: (c: Clip) => Ready | undefined;
  image: (url: string) => HTMLImageElement | undefined;
  hover: Hit | null;
  /** the camera point that is picked */
  point: { id: string; t: number } | null;
  snap: number | null;
  box: { x: number; y: number; w: number; h: number } | null;
}

export interface Hit {
  part: "ruler" | "empty" | "body" | "left" | "right" | "fadeIn" | "fadeOut" | "level" | "point" | "loopA" | "loopB";
  track?: Track;
  clip?: Clip;
  /** a camera point: seconds from the start of its clip */
  t?: number;
}

export const xOf = (v: View, t: number) => (t - v.scroll) * v.zoom;
export const timeAt = (v: View, x: number) => x / v.zoom + v.scroll;

export function rowsOf(p: Project, v: View): { track: Track; y: number }[] {
  let y = RULER + GAP - v.top;
  return p.tracks.map((track) => {
    const row = { track, y };
    y += track.h + GAP;
    return row;
  });
}

export const tracksHeight = (p: Project) => p.tracks.reduce((s, t) => s + t.h + GAP, GAP);

/** Where a camera point is drawn; one at the very edge of its clip stays inside. */
const pointX = (v: View, c: Clip, t: number) => clamp(xOf(v, c.start + t), xOf(v, c.start) + 8, Math.max(xOf(v, c.start) + 8, xOf(v, end(c)) - 9));
const pointY = (track: Track, y: number) => y + HEAD + (track.h - HEAD) / 2;

const levelY = (c: Clip, track: Track, y: number) => {
  const top = y + HEAD, room = track.h - HEAD - 4;
  const v = track.kind === "audio" ? clamp(c.gain, 0, 2) / 2 : clamp(c.opacity, 0, 1);
  return top + 2 + (1 - v) * room;
};
export const levelFrom = (track: Track, y: number, at: number) => clamp(1 - (at - y - HEAD - 2) / (track.h - HEAD - 4), 0, 1) * (track.kind === "audio" ? 2 : 1);

export function hit(s: Scene, x: number, y: number): Hit {
  const { p, view: v } = s;
  if (y < RULER) {
    if (p.loop.on && y > RULER - 14) {
      if (Math.abs(x - xOf(v, p.loop.a)) < 6) return { part: "loopA" };
      if (Math.abs(x - xOf(v, p.loop.b)) < 6) return { part: "loopB" };
    }
    return { part: "ruler" };
  }
  for (const { track, y: top } of rowsOf(p, v)) {
    if (y < top || y >= top + track.h + GAP) continue;
    // the clip drawn last is on top
    const list = p.events.filter((e) => e.track === track.id).sort((a, b) => b.start - a.start);
    for (const c of list) {
      const a = xOf(v, c.start), b = xOf(v, end(c));
      if (x < a - 3 || x > b + 3) continue;
      if (track.lock) return { part: "body", track, clip: c };
      const wide = b - a, o = s.overlaps.get(c.id);
      if (wide > 34 && y < top + HEAD) {
        if (Math.abs(x - (a + c.fadeIn * v.zoom + 5)) < 7 && !o?.before) return { part: "fadeIn", track, clip: c };
        if (Math.abs(x - (b - c.fadeOut * v.zoom - 5)) < 7 && !o?.after) return { part: "fadeOut", track, clip: c };
      }
      if (track.kind === "video" && Math.abs(y - pointY(track, top)) < 9) {
        const t = pointsOf(c).find((k) => k <= c.dur && Math.abs(x - pointX(v, c, k)) < 8);
        if (t !== undefined) return { part: "point", track, clip: c, t };
      }
      const edge = Math.min(EDGE, wide / 4);
      if (x < a + edge) return { part: "left", track, clip: c };
      if (x > b - edge) return { part: "right", track, clip: c };
      if (Math.abs(y - levelY(c, track, top)) < 4) return { part: "level", track, clip: c };
      return { part: "body", track, clip: c };
    }
    return { part: "empty", track };
  }
  return { part: "empty" };
}

const COLORS: Record<string, [string, string, string]> = {
  // body, head, line
  replay: ["#1a1826", "#3a3358", "#b5a4f3"],
  video: ["#141d29", "#28405e", "#8fb9ea"],
  image: ["#231c27", "#4d3b57", "#d6b0e2"],
  text: ["#282011", "#5f4a20", "#f3c878"],
  solid: ["#1c1b21", "#3c3a47", "#afadbb"],
  audio: ["#10201f", "#22494a", "#74cfc4"],
};

export function clipName(c: Clip, m?: Media): string {
  if (c.kind === "text") return c.text?.text.split("\n")[0] || "Text";
  if (c.kind === "solid") return "Color";
  return m?.name ?? "Missing file";
}

export function clock(t: number, fine = false): string {
  t = Math.max(0, t);
  const m = Math.floor(t / 60), s = t - m * 60;
  return `${m}:${fine ? s.toFixed(2).padStart(5, "0") : String(Math.floor(s)).padStart(2, "0")}`;
}

export function draw(g: CanvasRenderingContext2D, s: Scene) {
  const { p, view: v } = s;
  g.clearRect(0, 0, v.w, v.h);
  g.font = '500 11px "Be Vietnam Pro", "Segoe UI", sans-serif';
  g.textBaseline = "middle";
  const [step, minor] = steps(v.zoom);
  const first = Math.floor(v.scroll / step) * step, last = timeAt(v, v.w);

  for (const { track, y } of rowsOf(p, v)) {
    if (y > v.h || y + track.h < RULER) continue;
    g.fillStyle = s.hover?.track?.id === track.id ? "#111015" : "#0d0d10";
    g.fillRect(0, y, v.w, track.h);
  }
  g.fillStyle = "rgba(255,255,255,0.035)";
  for (let t = first; t < last; t += step) g.fillRect(Math.round(xOf(v, t)), RULER, 1, v.h);

  for (const { track, y } of rowsOf(p, v)) {
    if (y > v.h || y + track.h < RULER) continue;
    g.globalAlpha = track.mute ? 0.4 : 1;
    const list = p.events.filter((e) => e.track === track.id && end(e) > v.scroll && e.start < last).sort((a, b) => a.start - b.start);
    for (const c of list) drawClip(g, s, c, track, y);
    g.globalAlpha = 1;
    if (track.lock) {
      g.save();
      g.beginPath();
      g.rect(0, y, v.w, track.h);
      g.clip();
      g.strokeStyle = "rgba(255,255,255,0.05)";
      g.lineWidth = 3;
      for (let x = -track.h; x < v.w; x += 14) {
        g.beginPath();
        g.moveTo(x, y + track.h);
        g.lineTo(x + track.h, y);
        g.stroke();
      }
      g.restore();
    }
  }

  // markers and the loop reach through everything
  for (const m of p.markers) {
    const x = Math.round(xOf(v, m.t));
    if (x < -2 || x > v.w) continue;
    g.fillStyle = m.label === "beat" ? "rgba(116,207,196,0.16)" : "rgba(248,174,47,0.45)";
    g.fillRect(x, RULER, 1, v.h);
  }
  if (s.snap !== null) {
    g.fillStyle = "#b5a4f3";
    g.fillRect(Math.round(xOf(v, s.snap)), RULER, 1, v.h);
  }
  if (s.box) {
    g.fillStyle = "rgba(152,129,238,0.12)";
    g.strokeStyle = "rgba(152,129,238,0.8)";
    g.lineWidth = 1;
    g.fillRect(s.box.x, s.box.y, s.box.w, s.box.h);
    g.strokeRect(s.box.x + 0.5, s.box.y + 0.5, s.box.w, s.box.h);
  }

  g.fillStyle = "#08080a";
  g.fillRect(0, 0, v.w, RULER);
  g.fillStyle = "#1a1a1d";
  g.fillRect(0, RULER - 1, v.w, 1);
  if (p.loop.b > p.loop.a) {
    const a = xOf(v, p.loop.a), b = xOf(v, p.loop.b);
    g.fillStyle = p.loop.on ? "rgba(152,129,238,0.35)" : "rgba(255,255,255,0.08)";
    g.fillRect(a, RULER - 8, b - a, 7);
    g.fillStyle = p.loop.on ? "#9881ee" : "#807e8f";
    g.fillRect(a, RULER - 12, 2, 11);
    g.fillRect(b - 2, RULER - 12, 2, 11);
  }
  for (let t = first; t < last; t += minor) {
    const big = Math.abs(t / step - Math.round(t / step)) < 1e-4, x = Math.round(xOf(v, t));
    g.fillStyle = big ? "#807e8f" : "#33313d";
    g.fillRect(x, RULER - (big ? 9 : 5), 1, big ? 8 : 4);
    if (big) {
      g.fillStyle = "#9694a5";
      g.fillText(step < 1 ? clock(t, true) : clock(t), x + 4, 10);
    }
  }
  for (const m of p.markers) {
    const x = Math.round(xOf(v, m.t));
    if (x < -8 || x > v.w + 8) continue;
    if (m.label === "beat") {
      g.fillStyle = "#74cfc4";
      g.fillRect(x, RULER - 6, 1, 5);
      continue;
    }
    g.fillStyle = "#f8ae2f";
    g.beginPath();
    g.moveTo(x - 4, RULER - 11);
    g.lineTo(x + 5, RULER - 11);
    g.lineTo(x + 5, RULER - 6);
    g.lineTo(x + 0.5, RULER - 1);
    g.lineTo(x - 4, RULER - 6);
    g.fill();
  }
}

function steps(zoom: number): [number, number] {
  for (const [a, b] of [[0.1, 0.02], [0.25, 0.05], [0.5, 0.1], [1, 0.2], [2, 0.5], [5, 1], [10, 2], [15, 5], [30, 5], [60, 10], [120, 30], [300, 60], [600, 120]]) if (a * zoom >= 70) return [a, b];
  return [1800, 300];
}

function drawClip(g: CanvasRenderingContext2D, s: Scene, c: Clip, track: Track, y: number) {
  const v = s.view, a = xOf(v, c.start), b = xOf(v, end(c)), w = Math.max(2, b - a - 1), h = track.h;
  const m = c.media ? s.media.get(c.media) : undefined, r = c.kind === "media" ? s.ready(c) : undefined, o = s.overlaps.get(c.id) ?? { before: 0, after: 0, next: "fade" };
  const on = s.selected.has(c.id), over = s.hover?.clip?.id === c.id;
  const [body, head, line] = COLORS[track.kind === "audio" ? "audio" : c.kind === "media" ? (m?.kind ?? "solid") : c.kind];
  const l = Math.max(-4, a), rgt = Math.min(v.w + 4, a + w);
  g.save();
  g.beginPath();
  g.roundRect(a, y, w, h, Math.min(5, w / 2));
  g.clip();
  g.fillStyle = body;
  g.fillRect(l, y, rgt - l, h);

  const top = y + HEAD, room = h - HEAD;
  const img = track.kind === "video" && r?.strip ? s.image(r.strip.url) : undefined;
  if (img && r?.strip) {
    const st = r.strip, tw = (room * st.w) / st.h;
    for (let x = a + Math.max(0, Math.floor((l - a) / tw)) * tw; x < rgt; x += tw) {
      const i = clamp(Math.floor(srcAt(c, (x - a + tw / 2) / v.zoom) / st.step), 0, st.count - 1);
      g.drawImage(img, (i % st.cols) * st.w, Math.floor(i / st.cols) * st.h, st.w, st.h, x, top, tw + 0.5, room);
    }
    g.fillStyle = "rgba(8,8,10,0.18)";
    g.fillRect(l, top, rgt - l, room);
  } else if (c.kind === "solid") {
    g.fillStyle = c.color ?? "#000";
    g.fillRect(l, top, rgt - l, room);
  } else if (c.kind === "text") {
    g.fillStyle = "rgba(243,200,120,0.9)";
    g.font = '600 13px "Be Vietnam Pro", "Segoe UI", sans-serif';
    g.fillText(clipName(c), Math.max(a, 0) + 9, top + room / 2);
    g.font = '500 11px "Be Vietnam Pro", "Segoe UI", sans-serif';
  }
  if (track.kind === "audio" && r?.peaks) {
    const mid = top + room / 2, half = room / 2 - 2, peaks = r.peaks;
    g.fillStyle = line;
    g.globalAlpha *= 0.75;
    g.beginPath();
    for (let x = Math.floor(l); x < rgt; x++) {
      const t = (x - a) / v.zoom;
      const i0 = Math.floor(srcAt(c, t) * 100), i1 = Math.max(i0 + 1, Math.floor(srcAt(c, t + 1 / v.zoom) * 100));
      let peak = 0;
      const jump = Math.max(1, Math.floor((i1 - i0) / 24));
      for (let i = i0; i < i1; i += jump) peak = Math.max(peak, peaks[i] ?? 0);
      const g0 = loudness({ ...s.p, gain: 1 }, c, o, undefined, t);
      const e = Math.max(0.5, Math.min(1, Math.sqrt(peak / 255) * g0) * half);
      g.rect(x, mid - e, 1, e * 2);
    }
    g.fill();
    g.globalAlpha /= 0.75;
  }

  // fades and crossfades as darker corners
  g.fillStyle = "rgba(8,8,10,0.6)";
  const ramp = (x0: number, x1: number, up: boolean) => {
    g.beginPath();
    g.moveTo(x0, y);
    for (let i = 0; i <= 12; i++) {
      const k = i / 12;
      g.lineTo(x0 + (x1 - x0) * k, y + h * (up ? (1 - k) ** 2 : k ** 2));
    }
    g.lineTo(x1, y);
    g.fill();
  };
  if (o.before > 0) ramp(a, a + o.before * v.zoom, true);
  else if (c.fadeIn > 0) ramp(a, a + c.fadeIn * v.zoom, true);
  if (o.after === 0 && c.fadeOut > 0) ramp(b - c.fadeOut * v.zoom, b, false);

  // the level line: volume of sounds, opacity of pictures
  const ly = levelY(c, track, y);
  if (on || over || (track.kind === "audio" ? c.gain !== 1 : c.opacity !== 1)) {
    g.fillStyle = on ? "rgba(255,255,255,0.75)" : "rgba(255,255,255,0.4)";
    g.fillRect(l, Math.round(ly), rgt - l, 1);
  }

  // speed ramp
  if (c.ramp && c.ramp.length > 1 && track.kind === "video") {
    g.strokeStyle = "#f8ae2f";
    g.lineWidth = 1.5;
    g.beginPath();
    for (let x = l; x <= rgt; x += 3) {
      const yy = top + room - 3 - clamp(speedAt(c, (x - a) / v.zoom) / 3, 0, 1) * (room - 6);
      if (x === l) g.moveTo(x, yy); else g.lineTo(x, yy);
    }
    g.stroke();
  }

  // name
  g.fillStyle = on ? "#9881ee" : head;
  g.fillRect(l, y, rgt - l, HEAD - 1);
  const text = clipName(c, m), nx = Math.max(a, 0) + (on ? 13 : 7);
  g.fillStyle = on ? "#07080b" : "#efeef4";
  let extra = "";
  if (c.ramp && c.ramp.length > 1) extra = "speed curve";
  else if (Math.abs(c.speed - 1) > 0.001) extra = `${Math.round(c.speed * 100)}%`;
  if (c.fx.some((f) => f.on)) extra += (extra ? "  " : "") + "effects";
  if (w > 26) {
    g.save();
    g.beginPath();
    g.rect(nx, y, Math.max(0, b - nx - 8), HEAD);
    g.clip();
    g.fillText(text, nx, y + 9);
    if (extra) {
      g.fillStyle = on ? "#07080b" : line;
      g.fillText(extra, nx + g.measureText(text).width + 8, y + 9);
    }
    g.restore();
  }
  const wait = c.kind === "media" && !r?.url;
  if (wait && w > 60 && track.kind === "video") {
    g.fillStyle = r?.error || !m ? "#f96c7e" : "#b5a4f3";
    g.fillText(r?.error ? "Not ready: click to see why" : "Getting ready…", Math.max(a, 0) + 8, top + room / 2);
  }

  // kills
  if (m?.kills.length && track.kind === "video") {
    for (const k of m.kills) {
      const t = whenOf(c, k.t);
      if (t === null) continue;
      const x = a + t * v.zoom;
      g.fillStyle = "#f96c7e";
      g.beginPath();
      g.arc(x, y + h - 6, 3, 0, 7);
      g.fill();
    }
  }
  // camera points, with the line the picture glides along
  if (c.keys && track.kind === "video") {
    const yy = pointY(track, y), all = pointsOf(c).filter((t) => t >= 0 && t <= c.dur);
    if (all.length > 1) {
      g.fillStyle = "rgba(8,8,10,0.55)";
      const x0 = pointX(v, c, all[0]), x1 = pointX(v, c, all[all.length - 1]);
      g.fillRect(x0, yy - 2, x1 - x0, 4);
      g.fillStyle = "#efeef4";
      g.fillRect(x0, yy - 0.5, x1 - x0, 1);
    }
    for (const t of all) {
      const x = pointX(v, c, t), at = s.hover?.part === "point" && s.hover.clip?.id === c.id && s.hover.t === t;
      const picked = s.point?.id === c.id && Math.abs(s.point.t - t) < 0.012, k = at || picked ? 7.5 : 6;
      g.beginPath();
      g.moveTo(x, yy - k);
      g.lineTo(x + k, yy);
      g.lineTo(x, yy + k);
      g.lineTo(x - k, yy);
      g.closePath();
      g.fillStyle = picked ? "#9881ee" : "#efeef4";
      g.strokeStyle = "#08080a";
      g.lineWidth = 2;
      g.stroke();
      g.fill();
    }
  }
  for (const f of c.fx) {
    if (!f.on || !f.at || f.at === "always" || track.kind !== "video") continue;
    g.fillStyle = "rgba(248,174,47,0.8)";
    for (const t of hitTimes(s.p, c, f.at, m)) g.fillRect(a + t * v.zoom, y + HEAD - 3, 2, 3);
  }

  // handles
  if ((over || on) && w > 34 && !track.lock) {
    g.fillStyle = on ? "#07080b" : "#efeef4";
    if (!o.before) { g.beginPath(); g.arc(a + c.fadeIn * v.zoom + 5, y + 5, 2.5, 0, 7); g.fill(); }
    if (!o.after) { g.beginPath(); g.arc(b - c.fadeOut * v.zoom - 6, y + 5, 2.5, 0, 7); g.fill(); }
  }
  g.restore();
  g.strokeStyle = on ? "#9881ee" : "rgba(255,255,255,0.09)";
  g.lineWidth = on ? 1.5 : 1;
  g.beginPath();
  g.roundRect(a + 0.5, y + 0.5, w - 1, h - 1, Math.min(5, w / 2));
  g.stroke();

  // the transition into this clip
  if (o.before * v.zoom > 14 && track.kind === "video") {
    const x0 = a, x1 = a + o.before * v.zoom;
    g.fillStyle = "rgba(152,129,238,0.28)";
    g.fillRect(x0, y + HEAD, x1 - x0, h - HEAD);
    g.strokeStyle = "rgba(255,255,255,0.55)";
    g.lineWidth = 1;
    g.beginPath();
    g.moveTo(x0, y + h);
    g.lineTo(x1, y + HEAD);
    g.moveTo(x0, y + HEAD);
    g.lineTo(x1, y + h);
    g.stroke();
    if (x1 - x0 > 70 && c.trans !== "fade") {
      g.fillStyle = "#fff";
      g.fillText(TRANSITIONS.find((t) => t.id === c.trans)?.name ?? "", x0 + 6, y + h - 10);
    }
  }
}

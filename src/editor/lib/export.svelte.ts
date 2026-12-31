// Export choices and the way from the timeline to a video file.
import { ed } from "./store.svelte";
import { call } from "./bridge";
import { buildPlan } from "./plan";
import { heard, slowest } from "./frame";

export interface Preset {
  id: string;
  name: string;
  hint: string;
  height: number;
  fps: number;
  quality: number;
  maxMb: number;
}

/** Heights are for the short side of the picture, so upright videos work the same way. */
export const PRESETS: Preset[] = [
  { id: "youtube", name: "YouTube", hint: "1440p, so YouTube keeps it sharp", height: 1440, fps: 60, quality: 17, maxMb: 0 },
  { id: "hd", name: "1080p", hint: "Good for everything", height: 1080, fps: 60, quality: 18, maxMb: 0 },
  { id: "4k", name: "4K", hint: "Biggest and slowest", height: 2160, fps: 60, quality: 18, maxMb: 0 },
  { id: "discord", name: "Discord", hint: "Under 10 MB, sends without Nitro", height: 720, fps: 60, quality: 23, maxMb: 9.6 },
];

/** The same range and steps as the render page in the game (ReplayMenuScreen). */
export const FPS = [30, 60, 120, 240, 480, 960];
export const MOST_FPS = 1_000_000;

export interface Fewer { name: string; replay: boolean; own: number }
/** Clips whose files have fewer pictures than a video of `fps` frames a second shows. */
export async function fewer(fps: number): Promise<Fewer[]> {
  const p = ed.project, on = heard(p, "video"), out = new Map<string, Fewer>();
  for (const c of p.events) {
    const m = c.media ? ed.media.get(c.media) : undefined;
    if (!m || !on.has(c.track) || (m.kind !== "replay" && m.kind !== "video")) continue;
    const have = (m.kind === "replay" ? await call<number>("own_fps", { path: m.path }).catch(() => 0) : m.fps) * slowest(c);
    if (have > 0 && have < fps * 0.99 && have < (out.get(m.id)?.own ?? Infinity)) out.set(m.id, { name: m.name, replay: m.kind === "replay", own: have });
  }
  return [...out.values()].sort((a, b) => a.own - b.own);
}

export const choice = $state({ preset: "hd", height: 1080, fps: 60, quality: 18, maxMb: 0, codec: "h264", scale: 1, range: false });

/** The highest frame rate a video for Discord has (the same as DISCORD_FPS in the game). */
export const DISCORD_FPS = 60;
export function take(id: string) {
  const q = PRESETS.find((y) => y.id === id)!;
  if (id === "discord" && choice.fps > DISCORD_FPS) return;
  Object.assign(choice, { preset: id, height: q.height, fps: q.fps, quality: q.quality, maxMb: q.maxMb });
}
/** Any frame rate; above Discord's the small file made for it goes too: a limit of 10 MB leaves nothing of so many frames. */
export function rate(v: number) {
  choice.fps = Math.min(MOST_FPS, Math.max(1, Math.round(v)));
  const d = PRESETS.find((y) => y.id === "discord")!, hd = PRESETS.find((y) => y.id === "hd")!;
  if (choice.fps > DISCORD_FPS && choice.maxMb === d.maxMb) {
    choice.maxMb = 0;
    if (choice.height === d.height) choice.height = hd.height;
    if (choice.quality === d.quality) choice.quality = hd.quality;
  }
  choice.preset = "";
}

export async function startExport(out: string) {
  const p = ed.project, loop = p.loop.b > p.loop.a && choice.range;
  const short = Math.min(p.width, p.height);
  const plan = await buildPlan(p, {
    out, codec: choice.codec, quality: choice.quality, maxMb: choice.maxMb, scale: choice.scale, fps: choice.fps,
    height: Math.round((p.height * choice.height) / short / 2) * 2,
    from: loop ? p.loop.a : 0, to: loop ? p.loop.b : ed.length,
  });
  if (!plan.frames) throw "There is nothing on the timeline to export";
  ed.exporting = { state: "running", stage: "", progress: 0 };
  try {
    await call("export", plan);
  } catch (e) {
    ed.exporting = null;
    throw e;
  }
}

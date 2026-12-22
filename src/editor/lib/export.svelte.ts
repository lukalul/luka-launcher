// Export choices and the way from the timeline to a video file.
import { ed } from "./store.svelte";
import { call } from "./bridge";
import { buildPlan } from "./plan";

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

export const choice = $state({ preset: "hd", height: 1080, fps: 60, quality: 18, maxMb: 0, codec: "h264", scale: 1, range: false });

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

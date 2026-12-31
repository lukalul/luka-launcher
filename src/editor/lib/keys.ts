// Camera points: how the picture of a clip looks (size, place, turn, opacity) at one moment. It glides from point to
// point. Every value has its own list of keys underneath; here they are written, moved and removed together.
import type { Clip, Prop } from "./types";
import { clamp, valueAt } from "./frame";

const NEAR = 0.012;
const PROPS: Prop[] = ["scale", "x", "y", "rot", "opacity"];
const near = (a: number, b: number) => Math.abs(a - b) < NEAR;
const lists = (c: Clip) => Object.values(c.keys ?? {});

/** The moments of a clip's camera points, in seconds from its start. */
export function pointsOf(c: Clip): number[] {
  const out: number[] = [];
  for (const t of lists(c).flat().map((k) => k.t).sort((a, b) => a - b)) if (!out.length || !near(out[out.length - 1], t)) out.push(t);
  return out;
}

export const pointAt = (c: Clip, t: number) => pointsOf(c).find((p) => near(p, t));

/** Keeps how the picture looks at `t`. */
export function addPoint(c: Clip, t: number) {
  const now = PROPS.map((p) => valueAt(c, p, t));
  c.keys ??= {};
  PROPS.forEach((p, i) => {
    const list = (c.keys![p] ??= []);
    if (list.some((k) => near(k.t, t))) return;
    list.push({ t, v: now[i], ease: "smooth" });
    list.sort((a, b) => a.t - b.t);
  });
}

export function removePoint(c: Clip, t: number) {
  for (const [p, list] of Object.entries(c.keys ?? {}) as [Prop, { t: number; v: number }[]][]) {
    const i = list.findIndex((k) => near(k.t, t));
    if (i < 0) continue;
    if (list.length === 1) {
      c[p] = list[0].v;
      delete c.keys![p];
    } else list.splice(i, 1);
  }
  if (!lists(c).length) delete c.keys;
}

/** Moves a point in time, not past its neighbours; the moment it has now. */
export function movePoint(c: Clip, from: number, to: number): number {
  const all = pointsOf(c), i = all.findIndex((p) => near(p, from));
  if (i < 0) return from;
  const t = clamp(to, i ? all[i - 1] + 0.03 : 0, i < all.length - 1 ? all[i + 1] - 0.03 : c.dur);
  for (const list of lists(c)) for (const k of list) if (near(k.t, from)) k.t = t;
  return t;
}

/** Changes a value at one moment: for the whole clip, or in the camera point there (a new one if there is none yet). */
export function setKeyed(c: Clip, prop: Prop, t: number, v: number) {
  if (!lists(c).some((l) => l.length)) {
    c[prop] = v;
    return;
  }
  addPoint(c, t);
  c.keys![prop]!.find((k) => near(k.t, t))!.v = v;
}

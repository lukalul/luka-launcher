// Keyframes: changing a value that has keyframes writes one at this moment.
import type { Clip, Prop } from "./types";
import { valueAt } from "./frame";

const NEAR = 0.012;

export function setKeyed(c: Clip, prop: Prop, t: number, v: number) {
  const list = c.keys?.[prop];
  if (!list?.length) {
    c[prop] = v;
    return;
  }
  const k = list.find((x) => Math.abs(x.t - t) < NEAR);
  if (k) k.v = v;
  else {
    list.push({ t, v, ease: "smooth" });
    list.sort((a, b) => a.t - b.t);
  }
}

export function toggleKey(c: Clip, prop: Prop, t: number) {
  c.keys ??= {};
  const list = (c.keys[prop] ??= []);
  const i = list.findIndex((x) => Math.abs(x.t - t) < NEAR);
  if (i < 0) {
    const v = valueAt({ ...c, keys: { [prop]: list } }, prop, t);
    list.push({ t, v, ease: "smooth" });
    list.sort((a, b) => a.t - b.t);
    return;
  }
  c[prop] = list[i].v;
  list.splice(i, 1);
  if (!list.length) delete c.keys[prop];
}

export function keyState(c: Clip, prop: Prop, t: number): "none" | "some" | "here" {
  const list = c.keys?.[prop];
  if (!list?.length) return "none";
  return list.some((x) => Math.abs(x.t - t) < NEAR) ? "here" : "some";
}

// Cutting, trimming and stretching never change which moment of the source plays when.
import { crop, end, srcAt, srcEnd, valueAt, whenOf } from "../../src/editor/lib/frame";
import { newClip } from "../../src/editor/lib/types";
import type { Clip } from "../../src/editor/lib/types";

let failed = 0, ran = 0;
function near(what: string, a: number, b: number, by = 1e-6) {
  ran++;
  if (!(Math.abs(a - b) <= by)) { failed++; console.log(`FAIL ${what}: ${a} is not ${b}`); }
}
const base = (): Clip => ({
  ...newClip("v", { kind: "media" }), start: 10, dur: 4, in: 20,
  ramp: [{ t: 0, v: 1.5 }, { t: 0.4, v: 1.5 }, { t: 0.5, v: 0.4 }, { t: 0.7, v: 0.4 }, { t: 0.9, v: 1 }, { t: 1, v: 1 }],
  keys: { scale: [{ t: 0.5, v: 1, ease: "smooth" }, { t: 3, v: 2, ease: "linear" }] },
});
const flat = (): Clip => ({ ...base(), ramp: undefined, speed: 0.5 });

for (const [name, make] of [["ramp", base], ["one speed", flat]] as const) {
  const all = make();
  for (const cut of [0.3, 1.6, 1.83, 2.4, 3.9]) {
    const l = make(), r = make();
    crop(l, 0, cut);
    crop(r, cut, r.dur);
    near(`${name} meet`, end(l), r.start);
    near(`${name} ends`, end(r), end(all));
    near(`${name} seam`, srcEnd(l), r.in);
    for (let t = 0.01; t < 4; t += 0.13) {
      const part = t < cut ? l : r, at = t < cut ? t : t - cut;
      near(`${name} source at ${t.toFixed(2)} cut ${cut}`, srcAt(part, at), srcAt(all, t));
      near(`${name} keyframe at ${t.toFixed(2)} cut ${cut}`, valueAt(part, "scale", at), valueAt(all, "scale", t));
    }
    near(`${name} when`, whenOf(all, srcAt(all, cut))!, cut, 1e-4);
  }
  // trimmed and pulled out again
  const c = make();
  crop(c, 1, c.dur);
  crop(c, -1, c.dur);
  near(`${name} back in`, c.start, 10);
  near(`${name} back length`, c.dur, 4);
  near(`${name} back source`, srcEnd(c), srcEnd(all), name === "ramp" ? 1e-6 : 1e-6);
}
console.log(failed ? `${failed} of ${ran} checks failed` : `all ${ran} checks passed`);
process.exit(failed ? 1 : 0);

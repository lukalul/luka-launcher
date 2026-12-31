// Camera points: added, changed, moved and removed as one thing, whatever values are in them.
import { valueAt } from "../../src/editor/lib/frame";
import { addPoint, movePoint, pointAt, pointsOf, removePoint, setKeyed } from "../../src/editor/lib/keys";
import { newClip } from "../../src/editor/lib/types";

let failed = 0, ran = 0;
function same(what: string, a: unknown, b: unknown) {
  ran++;
  if (JSON.stringify(a) !== JSON.stringify(b)) { failed++; console.log(`FAIL ${what}: ${JSON.stringify(a)} is not ${JSON.stringify(b)}`); }
}
const c = { ...newClip("v", { kind: "media" }), start: 0, dur: 10 };
setKeyed(c, "scale", 1, 1.5);
same("without points the whole clip changes", [c.scale, c.keys], [1.5, undefined]);
addPoint(c, 2);
addPoint(c, 2.005);
same("one point", pointsOf(c), [2]);
setKeyed(c, "scale", 6, 3);
same("a change elsewhere is a second point", pointsOf(c), [2, 6]);
same("it glides", [valueAt(c, "scale", 0), valueAt(c, "scale", 4), valueAt(c, "scale", 9)], [1.5, 2.25, 3]);
setKeyed(c, "x", 6, 0.2);
same("both values in one point", [pointsOf(c).length, valueAt(c, "x", 2), valueAt(c, "x", 6)], [2, 0, 0.2]);
same("not past its neighbour", movePoint(c, 2, 8), 5.97);
same("not out of the clip", movePoint(c, 6, 12), 10);
same("moved", pointsOf(c), [5.97, 10]);
same("found", [pointAt(c, 10.004), pointAt(c, 7)], [10, undefined]);
removePoint(c, 5.97);
same("one is left", pointsOf(c), [10]);
removePoint(c, 10);
same("the last one leaves its look", [c.scale, c.x, c.keys], [3, 0.2, undefined]);
// a project from before: only the size has keys
const old = { ...newClip("v", { kind: "media" }), start: 0, dur: 10, keys: { scale: [{ t: 1, v: 1, ease: "smooth" as const }, { t: 5, v: 2, ease: "smooth" as const }] } };
same("old projects", pointsOf(old), [1, 5]);
movePoint(old, 5, 7);
same("old projects move", old.keys.scale[1], { t: 7, v: 2, ease: "smooth" });
console.log(`camera points: ${ran - failed} of ${ran} good`);
if (failed) process.exit(1);

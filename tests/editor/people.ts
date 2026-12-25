// Changed players of a clip: what the hidden game is told, which preview copy a clip uses, and that edits keep them.
import { gameLook, sorted, tidy, withChange } from "../../src/editor/lib/people";
import { complete, newClip, newProject } from "../../src/editor/lib/types";
import type { Cast, Clip, Media, Project } from "../../src/editor/lib/types";

let failed = 0, ran = 0;
function same(what: string, a: unknown, b: unknown) {
  ran++;
  const [x, y] = [JSON.stringify(a), JSON.stringify(b)];
  if (x !== y) { failed++; console.log(`FAIL ${what}: ${x} is not ${y}`); }
}
function differ(what: string, a: unknown, b: unknown) {
  ran++;
  if (JSON.stringify(a) === JSON.stringify(b)) { failed++; console.log(`FAIL ${what}: both are ${JSON.stringify(a)}`); }
}

const cast: Cast = { people: [{ who: "Steve", name: " &aSam ", skin: "ab.png", from: "me.png", slim: false }, { who: "Alex", hide: true }], hide: ["items", "players"] };

// ---- the words for the hidden game
same("unchanged", gameLook({}), {});
same("only a look", gameLook({ look: { "look.fov": "90" } }), { "look.fov": "90" });
same("nothing really changed", gameLook({ look: { "look.fov": "90" }, cast: { people: [{ who: "Steve", name: "Steve" }, { who: "Alex", name: " ", slim: true }], hide: [] } }), { "look.fov": "90" });
same("all words", gameLook({ look: { "hide.hud": "true" }, cast }), {
  "hide.hud": "true",
  "cast.0.who": "Alex", "cast.0.hide": "true",
  "cast.1.who": "Steve", "cast.1.name": "&aSam", "cast.1.skin": "ab.png", "cast.1.slim": "false",
  "cast.hide": "players,items",
});
same("the order of the edits does not matter", gameLook({ cast: { people: [...cast.people].reverse(), hide: ["players", "items"] } }), gameLook({ cast }));
same("where a skin came from does not matter", gameLook({ cast: { ...cast, people: cast.people.map((x) => ({ ...x, from: "other" })) } }), gameLook({ cast }));
same("arm width goes with the skin", tidy({ people: [{ who: "Steve", name: "Sam", slim: true }] }), { people: [{ who: "Steve", name: "Sam" }], hide: [] });
same("odd names are only names", tidy(withChange(withChange(undefined, "__proto__", { hide: true }), "constructor", { name: "x" }))?.people.length, 2);

// ---- the list
const players = ["Me", "Alex", "Steve", "Zoe"].map((name, i) => ({ name, near: i < 3 }));
same("changed first", sorted(players, { people: [{ who: "Zoe", hide: true }, { who: "Steve", name: "Sam" }, { who: "Alex" }], hide: [] }).map((p) => p.name), ["Steve", "Zoe", "Me", "Alex"]);
same("search", sorted(players, { people: [{ who: "Steve", name: "Sam" }], hide: [] }, "SA").map((p) => p.name), ["Steve"]);
same("a changed player who is not in the list", sorted(players, { people: [{ who: "Gone", hide: true }], hide: [] }).map((p) => p.name), ["Gone", "Me", "Alex", "Steve", "Zoe"]);

// ---- the project, through the editor itself with its Rust side played here
const asked: { name: string; args: Record<string, unknown> }[] = [];
const files = new Map<string, string>();
Object.assign(globalThis, { window: globalThis, location: { search: "?dev=1/test" } });
globalThis.fetch = (async (url: string, o?: { body: string }) => {
  const name = url.split("/call/")[1], args = JSON.parse(o?.body ?? "{}");
  asked.push({ name, args });
  let ok: unknown = null;
  if (name === "project_save") { files.set(args.file, JSON.stringify(args.project)); ok = args.file; }
  if (name === "project_load") ok = JSON.parse(files.get(args.file)!);
  if (name === "prepare") ok = { id: "x", job: 1 };
  return { json: async () => ({ ok }) };
}) as unknown as typeof fetch;
const { ed } = await import("../../src/editor/lib/store.svelte");
const { buildPlan } = await import("../../src/editor/lib/plan");
const settled = () => new Promise((r) => setTimeout(r, 5));
const prepared = () => asked.filter((x) => x.name === "prepare").map((x) => x.args.look);

const replay: Media = { id: "rec", kind: "replay", path: "a.sfr", name: "a", duration: 60, width: 1920, height: 1080, fps: 60, audio: true, picture: true, kills: [] };
const start: Project = newProject();
const [, video, sound] = start.tracks;
start.media.push(replay);
start.events.push(newClip(video.id, { id: "v1", media: "rec", dur: 10, link: "a" }), newClip(sound.id, { id: "s1", media: "rec", dur: 10, link: "a" }), newClip(video.id, { id: "v2", media: "rec", start: 20, dur: 10, in: 30 }));
files.set("old", JSON.stringify(start));
await ed.open("old");
await settled();
same("a project without changes loads", ed.project.events.map((c) => c.cast), [undefined, undefined, undefined]);
same("and uses the preview copy it always had", prepared(), [{}]);
same("under the same key", ed.readyKey(ed.project.events[0]), "rec");
const plain = await buildPlan(ed.project, { out: "", codec: "h264", quality: 18, maxMb: 0, from: 0, to: 99 });
same("the export asks for nothing new", plain.sources.map((s) => s.look), [{}, {}, {}]);

ed.select("v1");
ed.setCast(cast);
await settled();
const by = (id: string) => ed.project.events.find((c) => c.id === id)!;
same("picture and sound", [by("v1").cast, by("s1").cast], [tidy(cast), tidy(cast)]);
same("not the other clip", by("v2").cast, undefined);
same("one new preview copy", prepared(), [{}, gameLook({ cast })]);
same("used by both", ed.readyKey(by("v1")), ed.readyKey(by("s1")));
differ("another key", ed.readyKey(by("v1")), ed.readyKey(by("v2")));
const changed = await buildPlan(ed.project, { out: "", codec: "h264", quality: 18, maxMb: 0, from: 0, to: 99 });
same("the export draws the change", changed.sources.map((s) => Object.keys(s.look ?? {}).length > 0), [true, false, true]);

ed.undo();
same("undo", by("v1").cast, undefined);
ed.redo();
same("redo", by("v1").cast, tidy(cast));

const picture = (at: number) => ed.project.events.find((c) => c.track === video.id && Math.abs(c.start - at) < 1e-6) as Clip;
ed.select("v1");
ed.split(4);
same("split", [picture(0).cast, picture(4).cast], [tidy(cast), tidy(cast)]);
ed.selected = [picture(4).id];
ed.duplicate();
same("duplicate", picture(10).cast, tidy(cast));
ed.copy();
ed.paste(40);
same("paste", picture(40).cast, tidy(cast));
ed.selected = ["v2"];
ed.pasteLook();
same("paste the look", by("v2").cast, tidy(cast));

await ed.save();
same("saved and loaded", complete(JSON.parse(files.get("old")!)).events.map((c) => c.cast), ed.project.events.map((c) => c.cast));
await ed.open("old");
same("opened again", by("v1").cast, tidy(cast));
await settled();
same("no more copies than needed", new Set(prepared().map((x) => JSON.stringify(x))).size, 2);

ed.select("v1");
ed.setCast({ people: [{ who: "Alex", name: "Kim" }], hide: [] }, true);
same("all clips of the recording", new Set(ed.project.events.map((c) => JSON.stringify(c.cast))).size, 1);
ed.setCast(undefined, true);
same("back to the recording leaves nothing behind", ed.project.events.some((c) => "cast" in c), false);
same("and the first preview copy again", ed.readyKey(by("v1")), "rec");

console.log(failed ? `${failed} of ${ran} checks failed` : `all ${ran} checks passed`);
process.exit(failed ? 1 : 0);

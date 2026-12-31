// The export choices: Discord only up to its frame rate, and nothing of its small file left above it.
// the page the editor lives in is not there in Node
const g = globalThis as unknown as Record<string, unknown>;
g.window ??= g; g.location ??= { search: "" };
const { choice, PRESETS, rate, take } = await import("../../src/editor/lib/export.svelte");

let failed = 0, ran = 0;
function same(what: string, a: unknown, b: unknown) {
  ran++;
  if (JSON.stringify(a) !== JSON.stringify(b)) { failed++; console.log(`FAIL ${what}: ${JSON.stringify(a)} is not ${JSON.stringify(b)}`); }
}
const now = () => [choice.preset, choice.height, choice.fps, choice.quality, choice.maxMb];
const d = PRESETS.find((p) => p.id === "discord")!;
take("discord");
same("Discord at 60", now(), ["discord", d.height, 60, d.quality, d.maxMb]);
rate(30);
same("30 keeps the small file", now(), ["", d.height, 30, d.quality, d.maxMb]);
take("discord"); rate(240);
same("240 drops it", now(), ["", 1080, 240, 18, 0]);
take("discord");
same("not at 240", now(), ["", 1080, 240, 18, 0]);
rate(61); take("discord");
same("not at 61", choice.preset, "");
rate(60); take("discord");
same("at 60 again", choice.preset, "discord");
choice.height = 1440; rate(960);
same("an own size stays", now(), ["", 1440, 960, 18, 0]);
choice.maxMb = 200; rate(480);
same("an own limit stays", choice.maxMb, 200);
take("youtube");
same("the others can be taken at any rate", now().slice(0, 3), ["youtube", 1440, 60]);
rate(5e9);
same("the highest rate", choice.fps, 1_000_000);
console.log(`export: ${ran - failed} of ${ran} right`);
if (failed) process.exit(1);

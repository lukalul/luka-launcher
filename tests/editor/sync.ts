// "Sync hits to the beat" on made-up timelines whose beats and hits are known.
import { end, played, srcEnd, whenOf } from "../../src/editor/lib/frame";
import { LIMIT, NEAR, offBeat, shown, syncHits, type Hit } from "../../src/editor/lib/sync";
import { newClip, newProject, type Clip, type Media, type Project } from "../../src/editor/lib/types";

let failed = 0, ran = 0;
function yes(what: string, ok: boolean, more = "") {
  ran++;
  if (!ok) { failed++; console.log(`FAIL ${what} ${more}`); }
}
const near = (what: string, a: number, b: number, by = 1e-6) => yes(what, Math.abs(a - b) <= by, `${a} is not ${b}`);
let seed = 7;
const roll = () => { seed = (seed * 48271) % 2147483647; return seed / 2147483647; };

const file = (id: string, duration: number, kind: Media["kind"] = "video"): Media => ({ id, kind, path: id, name: id, duration, width: 1280, height: 720, fps: 60, audio: true, picture: kind !== "audio", kills: [] });
const grid = (bpm: number, first: number, until: number) => Array.from({ length: Math.floor(((until - first) * bpm) / 60) + 1 }, (_, i) => first + (i * 60) / bpm);
/** Hits as in a fight: half a second apart, now and then a pause. */
function fight(duration: number): Hit[] {
  const out: Hit[] = [];
  for (let t = 0.6 + roll(); t < duration - 0.3; t += roll() < 0.2 ? 1.5 + roll() * 2 : 0.5 + roll() * 0.25) out.push({ t, s: roll() < 0.08 ? 3 : 1 });
  return out;
}
/** Clips one after another, each with its sound. */
function timeline(list: { m: Media; in: number; dur: number; over?: Partial<Clip> }[]): Project {
  const p = newProject();
  p.media = [...new Set(list.map((x) => x.m)), file("song", 300, "audio")];
  let at = 0;
  list.forEach((x, i) => {
    for (const track of [p.tracks[1].id, p.tracks[2].id]) p.events.push({ ...newClip(track, { media: x.m.id, start: at, dur: x.dur, in: x.in, link: `l${i}`, ...x.over }) });
    at += x.dur;
  });
  p.events.push(newClip(p.tracks[3].id, { media: "song", start: 0, dur: at }));
  return p;
}
const videos = (p: Project) => p.events.filter((e) => e.track === p.tracks[1].id).sort((a, b) => a.start - b.start);

function sane(what: string, p: Project) {
  const v = videos(p);
  v.forEach((c, i) => {
    const m = p.media.find((x) => x.id === c.media)!;
    yes(`${what}: clip ${i} stays in its file`, c.in >= -1e-9 && srcEnd(c) <= m.duration + 1e-4 && c.dur > 0.2, `${c.in} to ${srcEnd(c)} of ${m.duration}`);
    if (i) near(`${what}: no gap before clip ${i}`, c.start, end(v[i - 1]), 1e-6);
    const sound = p.events.find((e) => e.link === c.link && e !== c)!;
    for (const k of ["start", "dur", "in", "speed"] as const) near(`${what}: sound ${k} of clip ${i}`, sound[k], c[k]);
    near(`${what}: sound plays the same`, played(sound, c.dur * 0.7), played(c, c.dur * 0.7));
    for (const r of c.ramp ?? []) yes(`${what}: speed`, Math.abs(r.v / c.speed - 1) <= LIMIT + 1e-6, String(r.v));
  });
}

// ---- many edits, songs of every tempo: whatever is said to be on the beat is
for (const stretch of [false, true]) {
  let worst = 0, sum = 0, on = 0, before = 0, all = 0, clips = 0, sync = 0, longest = 0;
  for (let round = 0; round < 60; round++) {
    const files = Array.from({ length: 3 }, (_, i) => file(`m${i}`, 20 + roll() * 20)), hits = new Map(files.map((m) => [m.id, fight(m.duration)]));
    const whole = round % 3 === 0; // whole files after each other: nothing to spare at the ends
    const p = timeline(Array.from({ length: 6 }, (_, i) => {
      const m = files[i % 3], dur = whole ? m.duration : 1.5 + roll() * 6;
      return { m, dur, in: whole ? 0 : roll() * (m.duration - dur) };
    }));
    const beats = grid(80 + roll() * 95, roll() * 0.5, end(p.events.at(-1)!) + 1);
    for (const c of videos(p)) for (const h of shown(c, hits.get(c.media!)!)) before += offBeat(beats, h.at) <= NEAR ? 1 : 0;
    const from = performance.now(), r = syncHits(p, beats, hits, { only: [], stretch });
    longest = Math.max(longest, performance.now() - from);
    sane(`round ${round}`, p);
    let mine = 0;
    for (const c of videos(p)) {
      const list = shown(c, hits.get(c.media!)!).map((h) => offBeat(beats, h.at));
      clips++;
      all += list.length;
      if (list.length) {
        sync += Math.min(...list) < 0.001 ? 1 : 0;
        for (const d of list.filter((d) => d <= NEAR)) { mine++; worst = Math.max(worst, d); sum += d; }
      }
    }
    on += mine;
    yes("the count is true", mine >= r.onBeat && r.hits <= all, `${mine} ${r.onBeat}`);
  }
  console.log(`${stretch ? "with speed" : "move only "}: ${sync} of ${clips} clips have a hit exactly on a beat; ${Math.round((100 * on) / all)}% of all hits on a beat (${Math.round((100 * before) / all)}% before), off by ${((1000 * sum) / on).toFixed(2)} ms, at most ${(1000 * worst).toFixed(1)} ms; ${longest.toFixed(0)} ms for the slowest`);
  yes("clips on the beat", sync / clips > 0.93, `${sync} of ${clips}`);
  yes("hits on the beat", on / all > (stretch ? 0.5 : 0.18), `${on} of ${all}`);
}

// ---- one clip, one hit: only what is shown moves
{
  const m = file("a", 30), beats = grid(120, 0, 20), p = timeline([{ m, in: 10, dur: 4 }]);
  const r = syncHits(p, beats, new Map([["a", [{ t: 11.63, s: 1 }]]]), { only: [], stretch: false });
  const [c] = videos(p);
  near("stays where it is", c.start, 0);
  near("stays as long", c.dur, 4);
  near("to the nearest beat", c.start + whenOf(c, 11.63)!, 1.5, 1e-6);
  yes("says so", r.clips === 1 && r.onBeat === 1 && r.empty === 0);
}
// ---- the most important hit wins
{
  const m = file("a", 30), beats = grid(60, 0, 20), p = timeline([{ m, in: 10, dur: 4 }]);
  syncHits(p, beats, new Map([["a", [{ t: 11.3, s: 1 }, { t: 12.55, s: 3 }]]]), { only: [], stretch: false });
  near("the kill is on the beat", offBeat(beats, whenOf(videos(p)[0], 12.55)!), 0, 1e-6);
}
// ---- two hits with a little speed
{
  const m = file("a", 30), beats = grid(120, 0, 20), p = timeline([{ m, in: 10, dur: 4 }]);
  syncHits(p, beats, new Map([["a", [{ t: 11.05, s: 1 }, { t: 12.12, s: 1 }, { t: 13.0, s: 1 }]]]), { only: [], stretch: true });
  const [c] = videos(p);
  for (const t of [11.05, 12.12, 13.0]) near(`hit ${t}`, offBeat(beats, whenOf(c, t)!), 0, 0.0005);
  sane("speed", p);
}
// ---- drawn ramps, slow clips, a clip that is not chosen, a locked track, a text over a clip that moves up
{
  const m = file("a", 30), beats = grid(100, 0.2, 40), hits = new Map([["a", [{ t: 4.1, s: 1 }, { t: 14.33, s: 1 }, { t: 21.4, s: 1 }]]]);
  const ramp = [{ t: 0, v: 1.6 }, { t: 0.4, v: 1.6 }, { t: 0.55, v: 0.4 }, { t: 1, v: 1.2 }];
  let p = timeline([{ m, in: 12, dur: 4, over: { ramp } }, { m, in: 20, dur: 4, over: { speed: 0.5 } }]);
  syncHits(p, beats, hits, { only: [], stretch: true });
  const [a, b] = videos(p);
  yes("a drawn ramp stays", JSON.stringify(a.ramp) === JSON.stringify(ramp));
  near("hit in a ramp", offBeat(beats, a.start + whenOf(a, 14.33)!), 0, 1e-4);
  near("hit in slow motion", offBeat(beats, b.start + whenOf(b, 21.4)!), 0, 1e-4);

  p = timeline([{ m, in: 12, dur: 4 }, { m, in: 20, dur: 4 }]);
  const old = structuredClone(p);
  syncHits(p, beats, hits, { only: [videos(p)[1].id], stretch: false });
  yes("only the chosen clip", JSON.stringify(videos(p)[0]) === JSON.stringify(videos(old)[0]) && videos(p)[1].in !== videos(old)[1].in);
  p = structuredClone(old);
  p.tracks[1].lock = true;
  syncHits(p, beats, hits, { only: [], stretch: false });
  yes("a locked track stays", JSON.stringify(p.events) === JSON.stringify(old.events));

  // the whole file: its end has nothing to spare, so the next clip comes sooner and the text over it too
  p = timeline([{ m, in: 0, dur: 30 }, { m, in: 12, dur: 4 }]);
  p.events.push(newClip(p.tracks[0].id, { kind: "text", start: 31, dur: 1 }));
  syncHits(p, beats, hits, { only: [], stretch: false });
  const [first, second] = videos(p);
  yes("ends sooner", first.dur < 30 && first.dur > 29, String(first.dur));
  near("no gap", second.start, end(first));
  near("the text moves along", p.events.at(-1)!.start - second.start, 1);
  near("the song stays", p.events.find((e) => e.media === "song")!.start, 0);
}
// ---- nothing to do
{
  const m = file("a", 30), p = timeline([{ m, in: 0, dur: 4 }]), old = JSON.stringify(p.events);
  const r = syncHits(p, grid(120, 0, 9), new Map(), { only: [], stretch: true });
  yes("no hits", r.clips === 0 && r.empty === 1 && JSON.stringify(p.events) === old);
}
console.log(failed ? `${failed} of ${ran} checks failed` : `all ${ran} checks passed`);
process.exit(failed ? 1 : 0);

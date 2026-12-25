// Preview against export, picture by picture. Paste into the console of a developer build with a recording on the
// timeline (two clips that overlap from 10 to 12 s). Answers the mean difference per case (0..255).
async function compare(only) {
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const base = structuredClone(ed.project), H = 720;
  const [a, b] = base.events.filter((e) => base.tracks.find((t) => t.id === e.track).kind === "video").sort((x, y) => x.start - y.start);
  const run = async (name, at, f) => {
    const p = structuredClone(base);
    f(p, p.events.find((e) => e.id === a.id), p.events.find((e) => e.id === b.id));
    ed.project = p;
    ed.selected = [];
    ed.playing = false;
    ed.time = at;
    for (let i = 0; i < 60; i++) {
      await wait(60);
      player.scale = H / p.height;
      player.touch();
      player.draw();
      const busy = [...player.pics.values()].some((x) => x.el && (x.el.seeking || x.el.readyState < 2));
      if (!busy && i > 4) break;
    }
    player.touch();
    player.draw();
    const c = player.painter.canvas, w = c.width, h = c.height;
    const take = (src) => { const k = new OffscreenCanvas(w / 4, h / 4), g = k.getContext("2d", { willReadFrequently: true }); g.imageSmoothingQuality = "high"; g.drawImage(src, 0, 0, w / 4, h / 4); return g.getImageData(0, 0, w / 4, h / 4).data; };
    const mine = take(c);
    const plan = await buildPlan(p, { out: "", codec: "h264", quality: 18, maxMb: 0, from: 0, to: 1e9, height: H, draft: true });
    const url = await call("frame", { ...plan, at: Math.round(at * p.fps) });
    const img = await createImageBitmap(await (await fetch(url)).blob());
    const theirs = take(img);
    let sum = 0, big = 0;
    for (let i = 0; i < mine.length; i++) if (i % 4 !== 3) { const d = Math.abs(mine[i] - theirs[i]); sum += d; if (d > 24) big++; }
    window.last = { mine: c.toDataURL("image/jpeg", 0.8), theirs: url };
    return [name, +(sum / (mine.length * 0.75)).toFixed(2), +((big / (mine.length * 0.75)) * 100).toFixed(1)];
  };
  const out = [], cases = [["plain", 5, () => {}]];
  for (const t of ["fade", "black", "white", "zoom", "push", "slide", "spin", "blur", "glitch", "wipe-right", "wipe-left", "wipe-down", "wipe-up", "circle", "diagonal", "blinds"]) cases.push([t, 10.8, (p, x, y) => { y.trans = t; }]);
  const fx = (type, k, at = "always") => (p, x) => x.fx.push({ id: type, type, on: true, at, p: k });
  cases.push(["color", 5, fx("color", { bright: 0.05, contrast: 1.3, sat: 1.5, warm: 0.5, tint: 0.2, fade: 0.1 })], ["split", 5, fx("split", { amount: 1 })], ["blur fx", 5, fx("blur", { amount: 0.4 })], ["vignette", 5, fx("vignette", { amount: 0.9 })], ["pixels", 5, fx("pixels", { cells: 60 })], ["shake", 5, fx("shake", { amount: 1, speed: 18 })], ["flash", 5, fx("flash", { amount: 0.5 })]);
  cases.push(["placed", 5, (p, x) => Object.assign(x, { x: 0.1, y: -0.12, scale: 0.6, rot: 24, opacity: 0.8 })], ["mirror", 5, (p, x) => Object.assign(x, { flip: true, rot: 10 })], ["zoomed", 5, (p, x) => Object.assign(x, { scale: 2.2, x: 0.2 })], ["upright", 5, (p) => Object.assign(p, { width: 1080, height: 1920 })], ["upright filled", 5, (p, x) => { Object.assign(p, { width: 1080, height: 1920 }); x.fit = "fill"; }], ["slow", 5, (p, x) => { x.speed = 0.5; }], ["ramp", 6, (p, x) => { x.ramp = [{ t: 0, v: 1 }, { t: 0.5, v: 0.4 }, { t: 1, v: 1 }]; }]);
  for (const blend of [1, 2, 3]) cases.push([`blend ${blend}`, 10.8, (p, x, y) => { y.trans = "slide"; y.blend = blend; }]);
  cases.push(["text", 5, (p) => p.events.push({ ...structuredClone(a), id: "text", kind: "text", media: undefined, link: undefined, track: p.tracks[0].id, start: 4, dur: 3, in: 0, rot: 8, fx: [], text: { text: "CLUTCH\nof the day", font: "Inter Variable", size: 0.16, bold: true, italic: false, color: "#ffd48a", stroke: 0.08, strokeColor: "#24123f", shadow: 0.5, box: 0.4, boxColor: "#103040", align: "center", spacing: 0.03 } })]);
  for (const [n, at, f] of cases) if (!only || only.includes(n)) out.push(await run(n, at, f).catch((e) => [n, String(e)]));
  ed.project = base;
  return out;
}
window.compare = compare;

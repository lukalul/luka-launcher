// Everything the editor's window knows. The project is replaced as a whole on every change, so undo is a list of
// earlier projects; drags change a copy (`live`) and only become a step when the mouse lets go.
import { call, listen, message } from "./bridge";
import { clamp, crop, end, lengthOf, overlaps, played, srcEnd, stacked, whenOf } from "./frame";
import { addPoint, removePoint } from "./keys";
import { complete, newClip, newId, newProject, newTrack, TEXT, type Cast, type Clip, type Fx, type Media, type Project, type Track } from "./types";
import { defaults, fxType } from "./fx";
import { gameLook, tidy } from "./people";
import { syncHits, type Hit } from "./sync";
import { Growing } from "./growing";

export interface Job {
  id: number;
  kind: string;
  title: string;
  key: string;
  state: "waiting" | "running" | "done" | "error" | "stopped";
  progress: number;
  message: string;
  secondsLeft: number | null;
}

export interface Recording {
  path: string;
  name: string;
  key: string;
  mc: string;
  bytes: number;
  modified: number;
  info: { duration: number; player: string; kills: { t: number; victim: string }[] } | null;
  strip: Strip | null;
  /** there is a preview copy of it */
  film?: boolean;
  error?: string;
}

export interface Strip {
  url: string;
  count: number;
  cols: number;
  w: number;
  h: number;
  step: number;
}

/** A file on its way to the preview. */
export interface Ready {
  id: string;
  url?: string;
  job?: number;
  error?: string;
  strip?: Strip | null;
  peaks?: Uint8Array;
  beats?: number[];
  /** the preview copy while it is being written: what is there of it can be played */
  growing?: Growing;
}

export interface Hello {
  version: string;
  ffmpeg: boolean;
  /** there is one, but it cannot write H.264 */
  ffmpegWithoutH264: boolean;
  gpu: string;
  hevc: boolean;
  av1: boolean;
  versions: string[];
  exports: string;
  settings: Record<string, unknown>;
  windows: boolean;
  linux: boolean;
  /** the recording to start with */
  open: string | null;
}

export interface ExportState {
  state: "running" | "done" | "error" | "stopped";
  stage: string;
  progress: number;
  message?: string;
  out?: string;
  clip?: number;
  clips?: number;
  fps?: number;
  secondsLeft?: number;
  seconds?: number;
  bytes?: number;
}

export interface Drag {
  label: string;
  paths?: string[];
  range?: { a: number; b: number };
  text?: Partial<Clip>;
  fx?: string;
  trans?: string;
  x: number;
  y: number;
}

const lookKey = (look?: Record<string, string>) => (look && Object.keys(look).length ? JSON.stringify(Object.entries(look).sort()) : "");

/** Whether the window can play what every preview copy is. */
const playsVideo = () => document.createElement("video").canPlayType('video/mp4; codecs="avc1.640028"') !== "";

class Store {
  hello = $state.raw<Hello | null>(null);
  screen = $state<"start" | "edit">("start");
  file = $state("");
  project = $state.raw<Project>(newProject());
  selected = $state.raw<string[]>([]);
  time = $state(0);
  playing = $state(false);
  jobs = $state.raw<Job[]>([]);
  paused = $state(false);
  recordings = $state.raw<Recording[]>([]);
  ready = $state.raw<Record<string, Ready>>({});
  exporting = $state.raw<ExportState | null>(null);
  /** Linux: this system's WebKitGTK cannot play the preview copies */
  noVideo = $state(false);
  toast = $state.raw<{ text: string; bad: boolean; id: number } | null>(null);
  snap = $state(true);
  /** the camera point picked on the timeline or in the list: Delete removes it instead of the clip */
  point = $state.raw<{ id: string; t: number } | null>(null);
  ripple = $state(false);
  /** counts up when the timeline should show everything */
  fit = $state(0);
  saved = $state(true);
  zoom = $state(40);
  scroll = $state(0);
  tab = $state<"media" | "text" | "effects" | "transitions" | "montage">("media");
  dialog = $state<"" | "export" | "project" | "keys">("");
  /** something from the library on its way to the timeline, under the mouse */
  drag = $state.raw<Drag | null>(null);
  private past = $state.raw<Project[]>([]);
  private future = $state.raw<Project[]>([]);
  private before: Project | null = null;
  private asked = new Set<string>();
  private saveTimer = 0;
  private clipboard: Clip[] = [];

  overlaps = $derived(overlaps(this.project));
  length = $derived(lengthOf(this.project));
  media = $derived(new Map(this.project.media.map((m) => [m.id, m])));
  chosen = $derived(this.project.events.filter((e) => this.selected.includes(e.id)));
  /** the clip the panel on the right is about: the one with a picture when a linked pair is selected */
  focus = $derived(this.chosen.find((e) => this.trackOf(e)?.kind === "video") ?? this.chosen[0]);
  canUndo = $derived(this.past.length > 0);
  canRedo = $derived(this.future.length > 0);

  trackOf = (c: Clip): Track | undefined => this.project.tracks.find((t) => t.id === c.track);

  async start() {
    listen<{ jobs: Job[]; paused: boolean }>("jobs", (v) => { this.jobs = v.jobs; this.paused = v.paused; });
    listen<Job>("job-end", (j) => void this.jobEnded(j));
    listen<{ path: string; info: Recording["info"]; strip?: Strip | null; error?: string }>("recording", (v) => {
      this.recordings = this.recordings.map((r) => (r.path === v.path ? { ...r, info: v.info, strip: r.strip ?? v.strip ?? null, error: v.error ?? undefined } : r));
      if (!v.strip) return;
      for (const m of this.project.media) if (m.path === v.path) for (const [key, r] of Object.entries(this.ready)) if (key.startsWith(m.id) && !r.strip) this.put(key, { strip: v.strip });
    });
    listen<Hello>("hello", (v) => (this.hello = v));
    listen<ExportState>("export", (v) => (this.exporting = v));
    this.hello = await call<Hello>("hello");
    if (this.hello.linux && !playsVideo()) this.noVideo = true;
    const read = this.loadRecordings();
    if (this.hello.open) await this.fromRecording(this.hello.open);
    else {
      // most likely the next one to be edited: the game that draws it is ready by the time it is on the timeline
      await read;
      this.warm();
    }
  }

  /** The project named after this recording, or a new one with it on the timeline (Replays > Edit in the launcher). */
  async fromRecording(path: string) {
    const name = path.replace(/^.*[\\/]/, "").replace(/\.sfr$/i, "");
    const known = await call<{ file: string }[]>("projects").catch(() => []);
    if (known.some((p) => p.file === name)) return this.open(name);
    await this.create(name, newProject());
    await this.place([path]);
  }

  async loadRecordings() {
    this.recordings = await call<Recording[]>("recordings");
  }

  say(text: string, bad = false) {
    const id = Date.now();
    this.toast = { text, bad, id };
    setTimeout(() => { if (this.toast?.id === id) this.toast = null; }, bad ? 7000 : 3000);
  }

  /** Runs something that can fail and shows why. */
  async try<T>(f: () => Promise<T>): Promise<T | undefined> {
    try {
      return await f();
    } catch (e) {
      this.say(message(e), true);
      return undefined;
    }
  }

  // ---------------------------------------------------------------- project

  /** the small picture of the project on the start screen; `shoot` is the player's, and gives none for a black frame */
  private cover?: string;
  shoot: () => string | undefined = () => undefined;

  async open(name: string) {
    await this.try(async () => {
      const p = await call<Project & { cover?: string }>("project_load", { file: name });
      this.cover = p.cover;
      this.use(complete(p), name);
      this.saved = true;
    });
  }

  async create(name: string, p: Project) {
    await this.try(async () => {
      const file = await call<string>("project_save", { file: name, new: true, project: p });
      this.cover = undefined;
      this.use(p, file);
      this.saved = true;
    });
  }

  private use(p: Project, file: string) {
    this.project = p;
    this.file = file;
    this.past = [];
    this.future = [];
    this.selected = [];
    this.time = 0;
    this.playing = false;
    this.screen = "edit";
    this.prepareUsed();
    this.warm();
  }

  /** The game that encodes takes a while to start: done while nothing waits for it. `used` = the project's own recordings count, whether they have a preview copy or not. */
  warm(used = false) {
    const own = new Set(this.project.media.map((m) => m.path));
    const next = this.recordings.find((r) => (used ? own.has(r.path) : !r.film));
    if (next && this.hello?.versions.includes(next.mc)) void call("warm", { mc: next.mc }).catch(() => {});
  }

  async save() {
    if (!this.file) return;
    clearTimeout(this.saveTimer);
    await this.try(async () => {
      this.cover = this.shoot() ?? this.cover;
      await call("project_save", { file: this.file, project: { ...this.project, cover: this.cover } });
      this.saved = true;
    });
  }

  private changed() {
    this.saved = false;
    clearTimeout(this.saveTimer);
    this.saveTimer = window.setTimeout(() => void this.save(), 1500);
    this.prepareUsed();
  }

  /** One finished change. */
  edit(f: (p: Project) => void) {
    const next = structuredClone(this.before ?? this.project);
    f(next);
    this.past = [...this.past.slice(-199), this.before ?? this.project];
    this.before = null;
    this.future = [];
    this.project = next;
    this.changed();
  }

  /** A change still being dragged: always from the state before the drag. */
  live(f: (p: Project) => void) {
    this.before ??= this.project;
    const next = structuredClone(this.before);
    f(next);
    this.project = next;
  }

  /** Ends a drag: the result is one step. */
  settle() {
    if (!this.before) return;
    if (this.before !== this.project) {
      this.past = [...this.past.slice(-199), this.before];
      this.future = [];
      this.changed();
    }
    this.before = null;
  }

  cancelLive() {
    if (this.before) this.project = this.before;
    this.before = null;
  }

  undo() {
    const p = this.past[this.past.length - 1];
    if (!p) return;
    this.future = [this.project, ...this.future];
    this.past = this.past.slice(0, -1);
    this.project = p;
    this.selected = this.selected.filter((id) => p.events.some((e) => e.id === id));
    this.changed();
  }

  redo() {
    const p = this.future[0];
    if (!p) return;
    this.past = [...this.past, this.project];
    this.future = this.future.slice(1);
    this.project = p;
    this.changed();
  }

  // ---------------------------------------------------------------- files for the preview

  readyKey = (c: Clip) => (c.media ? c.media + lookKey(gameLook(c)) : "");
  readyOf = (c: Clip): Ready | undefined => this.ready[this.readyKey(c)];

  private put(key: string, v: Partial<Ready>) {
    this.ready = { ...this.ready, [key]: { ...(this.ready[key] ?? { id: "" }), ...v } };
  }

  private prepareUsed() {
    for (const c of this.project.events) {
      const m = c.media ? this.media.get(c.media) : undefined;
      if (m) void this.prepare(m, gameLook(c), true);
    }
  }

  async prepare(m: Media, look?: Record<string, string>, used = false) {
    const key = m.id + lookKey(look);
    const now = this.ready[key];
    if (now?.url || (this.asked.has(key + used) && !now?.error)) return;
    this.asked.add(key + used);
    try {
      const { grows, duration, ...r } = await call<{ id: string; url?: string; job?: number; grows?: string; duration?: number }>("prepare", { path: m.path, look: look ?? {}, used });
      // the pictures in the recording itself, until there is a preview copy to take finer ones from
      const rough = this.ready[key]?.strip ?? this.recordings.find((x) => x.path === m.path)?.strip ?? undefined;
      if (r.url) this.ready[key]?.growing?.end();
      const growing = grows ? (this.ready[key]?.growing ?? new Growing(r.id, grows, duration ?? m.duration)) : undefined;
      this.put(key, { ...r, strip: rough, error: undefined, growing });
      if (r.url) await this.extras(key, m.path, r.id);
    } catch (e) {
      this.put(key, { error: message(e) });
    }
  }

  private async extras(key: string, path: string, id: string) {
    const r = await call<{ strip: Strip | null; peaks: string | null }>("extras", { path, id });
    this.put(key, { strip: r.strip, peaks: r.peaks ? new Uint8Array(await (await fetch(r.peaks)).arrayBuffer()) : undefined });
  }

  private async jobEnded(j: Job) {
    for (const [key, r] of Object.entries(this.ready)) {
      if (r.id !== j.key || r.url) continue;
      const m = this.project.media.find((x) => key.startsWith(x.id));
      if (!m) continue;
      if (j.state === "done") {
        const look = key.slice(m.id.length);
        this.asked.delete(key + true);
        await this.prepare(m, look ? Object.fromEntries(JSON.parse(look)) : undefined, true);
      } else {
        r.growing?.end();
        this.put(key, { growing: undefined, error: j.state === "stopped" ? "Stopped" : j.message, job: undefined });
      }
    }
    if (j.kind === "preview" && j.state === "done") void this.loadRecordings();
  }

  retry(m: Media, look?: Record<string, string>) {
    const key = m.id + lookKey(look);
    this.asked.delete(key + true);
    this.asked.delete(key + false);
    this.put(key, { error: undefined });
    void this.prepare(m, look, true);
  }

  // ---------------------------------------------------------------- adding things

  async addFiles(paths: string[]): Promise<Media[]> {
    const out: Media[] = [];
    for (const path of paths) {
      const known = this.project.media.find((m) => m.path === path) ?? out.find((m) => m.path === path);
      if (known) {
        out.push(known);
        continue;
      }
      const v = await this.try(() => call<Media & { key: string }>("open", { path }));
      if (!v) continue;
      const m: Media = { ...v, id: v.key };
      out.push(m);
    }
    const fresh = [...new Map(out.map((m) => [m.id, m])).values()].filter((m) => !this.project.media.some((x) => x.id === m.id));
    if (fresh.length) this.edit((p) => p.media.push(...fresh));
    for (const m of fresh) void this.prepare(m);
    return out;
  }

  /** The clips a file becomes: a picture and its sound, linked. */
  clipsFor(p: Project, m: Media, at: number, videoTrack?: string, audioTrack?: string, from = 0, until = m.duration): Clip[] {
    const still = m.kind === "image";
    const dur = still ? 5 : Math.max(0.05, until - from);
    const link = m.picture && m.audio ? newId() : undefined;
    const out: Clip[] = [];
    if (m.picture) {
      let v = p.tracks.find((t) => t.id === videoTrack && t.kind === "video") ?? p.tracks.filter((t) => t.kind === "video").at(-1);
      if (!v) p.tracks.unshift((v = newTrack("video", "Video")));
      out.push(newClip(v.id, { media: m.id, start: at, dur, in: from, link }));
    }
    if (m.audio) {
      let a = p.tracks.find((t) => t.id === audioTrack && t.kind === "audio") ?? (m.picture ? p.tracks.find((t) => t.kind === "audio") : p.tracks.filter((t) => t.kind === "audio").at(-1));
      if (!a) p.tracks.push((a = newTrack("audio", "Sound")));
      out.push(newClip(a.id, { media: m.id, start: at, dur, in: from, link }));
    }
    return out;
  }

  /** Puts files on the timeline one after another. */
  async place(paths: string[], at?: number, track?: string, range?: { a: number; b: number }) {
    const list = await this.addFiles(paths);
    if (!list.length) return;
    const ids: string[] = [], first = !this.project.events.length;
    this.edit((p) => {
      let t = at ?? this.freeEnd(p, list[0]);
      for (const m of list) {
        const clips = this.clipsFor(p, m, t, track, track, range?.a ?? 0, range?.b ?? m.duration);
        p.events.push(...clips);
        ids.push(...clips.map((c) => c.id));
        t += clips[0].dur;
      }
    });
    this.selected = ids;
    if (first) this.fit++;
  }

  /** After the last clip of the track this file would go to. */
  private freeEnd(p: Project, m: Media): number {
    const track = m.picture ? p.tracks.filter((t) => t.kind === "video").at(-1) : p.tracks.filter((t) => t.kind === "audio").at(-1);
    return p.events.filter((e) => e.track === track?.id).reduce((x, e) => Math.max(x, end(e)), 0);
  }

  addText(over: Partial<Clip> = {}, at = this.time) {
    const c = newClip("", { kind: "text", start: at, dur: 3, text: { ...TEXT }, animIn: "pop", animOut: "fade", ...over });
    this.edit((p) => {
      const free = p.tracks.filter((t) => t.kind === "video").find((t) => !p.events.some((e) => e.track === t.id && (e.kind === "media" || (e.start < at + c.dur && end(e) > at))));
      const t = p.tracks.find((x) => x.id === over.track) ?? free ?? newTrack("video", "Text", 50);
      if (!p.tracks.includes(t)) p.tracks.unshift(t);
      c.track = t.id;
      p.events.push(c);
    });
    this.selected = [c.id];
    // past the moment it takes to appear, so that it can be seen at once
    if (!this.playing && at === this.time) this.seek(at + c.animLen);
  }

  addTrack(kind: "video" | "audio") {
    this.edit((p) => {
      const n = p.tracks.filter((t) => t.kind === kind).length + 1;
      const t = newTrack(kind, kind === "video" ? `Video ${n}` : `Sound ${n}`);
      if (kind === "video") p.tracks.unshift(t); else p.tracks.push(t);
    });
  }

  removeTrack(id: string) {
    this.edit((p) => { p.tracks = p.tracks.filter((t) => t.id !== id); p.events = p.events.filter((e) => e.track !== id); });
    this.selected = this.selected.filter((s) => this.project.events.some((e) => e.id === s));
  }

  track(id: string, f: (t: Track) => void) {
    this.edit((p) => { const t = p.tracks.find((x) => x.id === id); if (t) f(t); });
  }

  // ---------------------------------------------------------------- editing clips

  /** The clips and everything linked to them. */
  withLinked(ids: string[], p = this.project): string[] {
    const links = new Set(p.events.filter((e) => ids.includes(e.id) && e.link).map((e) => e.link));
    return p.events.filter((e) => ids.includes(e.id) || (e.link && links.has(e.link))).map((e) => e.id);
  }

  select(id: string, add = false) {
    this.point = null;
    const all = this.withLinked([id]);
    if (add) this.selected = all.every((x) => this.selected.includes(x)) ? this.selected.filter((x) => !all.includes(x)) : [...new Set([...this.selected, ...all])];
    else this.selected = all;
  }

  /** Changes the selected clips (only those the change makes sense for). */
  change(f: (c: Clip) => void, only?: "video" | "audio", live = false) {
    const ids = this.selected;
    (live ? this.live : this.edit).call(this, (p: Project) => {
      for (const c of p.events) if (ids.includes(c.id) && (!only || p.tracks.find((t) => t.id === c.track)?.kind === only)) f(c);
    });
  }

  split(at = this.time) {
    const pick = this.chosen.filter((c) => at > c.start + 0.01 && at < end(c) - 0.01);
    const list = pick.length ? this.withLinked(pick.map((c) => c.id)) : this.project.events.map((e) => e.id);
    const right: string[] = [];
    const links = new Map<string, string>();
    this.edit((p) => {
      for (const c of [...p.events]) {
        if (!list.includes(c.id) || at <= c.start + 0.01 || at >= end(c) - 0.01 || p.tracks.find((t) => t.id === c.track)?.lock) continue;
        const cut = at - c.start;
        const b: Clip = { ...structuredClone(c), id: newId(), fadeIn: 0, trans: "fade" };
        crop(b, cut, c.dur);
        if (c.link) {
          if (!links.has(c.link)) links.set(c.link, newId());
          b.link = links.get(c.link);
        }
        crop(c, 0, cut);
        c.fadeOut = 0;
        if (c.kind === "text") { c.animOut = "none"; b.animIn = "none"; }
        p.events.push(b);
        right.push(b.id);
      }
    });
    if (pick.length) this.selected = right;
  }

  /** The selected clip whose picture is under the playhead, and where in it. */
  get camera(): { clip: Clip; t: number } | null {
    const c = this.chosen.find((x) => this.trackOf(x)?.kind === "video" && this.time >= x.start - 0.001 && this.time <= end(x) + 0.001);
    return c ? { clip: c, t: Math.min(c.dur, Math.max(0, this.time - c.start)) } : null;
  }

  /** Keeps how the picture looks now as a camera point, on the selected clip or the one under the playhead. */
  addPoint() {
    if (!this.camera) {
      const under = this.project.events.filter((x) => this.trackOf(x)?.kind === "video" && this.time >= x.start && this.time <= end(x));
      if (!under.length) return this.say("Move the white line onto a clip first");
      this.select(stacked(this.project).filter((x) => under.some((y) => y.id === x.id)).at(-1)?.id ?? under[0].id);
    }
    const { clip, t } = this.camera!;
    this.edit((p) => addPoint(p.events.find((x) => x.id === clip.id)!, t));
    this.point = { id: clip.id, t };
  }

  removePoint(id: string, t: number) {
    this.edit((p) => removePoint(p.events.find((x) => x.id === id)!, t));
    this.point = null;
  }

  remove(ripple = this.ripple) {
    if (this.point) return this.removePoint(this.point.id, this.point.t);
    if (!this.selected.length) return;
    const ids = this.selected.filter((id) => !this.trackOf(this.project.events.find((e) => e.id === id)!)?.lock);
    this.edit((p) => {
      const gone = p.events.filter((e) => ids.includes(e.id));
      p.events = p.events.filter((e) => !ids.includes(e.id));
      if (ripple && gone.length) closeGap(p, Math.min(...gone.map((e) => e.start)), Math.max(...gone.map(end)));
    });
    this.selected = [];
  }

  /** Trims the clips under the playhead (or the selected ones) to start or end here. */
  trimHere(side: "in" | "out") {
    const at = this.time;
    const list = this.withLinked((this.chosen.length ? this.chosen : this.project.events).filter((c) => at > c.start + 0.01 && at < end(c) - 0.01).map((c) => c.id));
    this.edit((p) => {
      let cut = 0;
      for (const c of p.events) {
        if (!list.includes(c.id)) continue;
        cut = side === "in" ? at - c.start : end(c) - at;
        if (side === "in") trimStart(c, at); else crop(c, 0, at - c.start);
      }
      if (this.ripple && cut > 0) closeGap(p, side === "in" ? at - cut : at, side === "in" ? at : at + cut);
      if (this.ripple && side === "in") for (const c of p.events) if (list.includes(c.id)) c.start = Math.max(0, c.start - cut);
    });
    if (this.ripple && side === "in") this.time = Math.max(0, Math.min(...this.project.events.filter((e) => list.includes(e.id)).map((e) => e.start)));
  }

  copy() {
    if (this.chosen.length) this.clipboard = structuredClone(this.chosen);
  }

  paste(at = this.time) {
    if (!this.clipboard.length) return;
    const first = Math.min(...this.clipboard.map((c) => c.start));
    const links = new Map<string, string>();
    const list = this.clipboard.map((c) => {
      if (c.link && !links.has(c.link)) links.set(c.link, newId());
      return { ...structuredClone(c), id: newId(), start: at + c.start - first, link: c.link && links.get(c.link) };
    });
    this.edit((p) => p.events.push(...list.filter((c) => p.tracks.some((t) => t.id === c.track))));
    this.selected = list.map((c) => c.id);
  }

  duplicate() {
    this.copy();
    this.paste(Math.max(...this.chosen.map(end)));
  }

  /** Copies the look of the clip in the clipboard (effects, color, placement) onto the selected ones. */
  pasteLook() {
    const from = this.clipboard.find((c) => c.kind !== "media" || this.media.get(c.media!)?.picture) ?? this.clipboard[0];
    if (!from) return;
    this.change((c) => {
      const { fx, opacity, x, y, scale, rot, fit, flip, blend, keys, look, cast } = structuredClone(from);
      Object.assign(c, { fx: fx.map((f) => ({ ...f, id: newId() })), opacity, x, y, scale, rot, fit, flip, blend, keys, look });
      // the players of another recording are other people
      if (c.media === from.media) c.cast = cast;
    }, "video");
  }

  /** Changes the players in the selected clips of the focused recording, or in all its clips. The sound of a clip gets
   *  the same: both play from one preview copy. */
  setCast(cast: Cast | undefined, all = false) {
    const media = this.focus?.media, next = tidy(cast), ids = this.withLinked(this.selected);
    if (!media) return;
    this.edit((p) => {
      for (const c of p.events) {
        if (c.media !== media || (!all && !ids.includes(c.id))) continue;
        if (next) c.cast = structuredClone(next); else delete c.cast;
      }
    });
  }

  link(on: boolean) {
    const id = on ? newId() : undefined;
    this.change((c) => (c.link = id));
  }

  /** Stretches or squeezes clips to a new speed; what they show stays the same. */
  setSpeed(v: number, live = false) {
    v = clamp(v, 0.05, 20);
    this.change((c) => {
      if (c.kind !== "media" || this.media.get(c.media!)?.kind === "image") return;
      const src = played(c, c.dur);
      delete c.ramp;
      c.speed = v;
      const next = src / v, k = next / c.dur;
      for (const keys of Object.values(c.keys ?? {})) for (const x of keys) x.t *= k;
      c.dur = next;
    }, undefined, live);
  }

  /** A ramp over the same length; the clip is shortened when its recording ends earlier. */
  setRamp(points: { t: number; v: number }[] | undefined, live = false) {
    this.change((c) => {
      if (c.kind !== "media" || this.media.get(c.media!)?.kind === "image") return;
      if (points) c.ramp = points; else delete c.ramp;
      this.keepInside(c);
    }, undefined, live);
  }

  /** A clip never runs past the end of its file. */
  keepInside(c: Clip) {
    const m = c.media ? this.media.get(c.media) : undefined;
    if (!m || m.kind === "image") return;
    c.in = clamp(c.in, 0, Math.max(0, m.duration - 0.02));
    if (srcEnd(c) <= m.duration + 1e-4) return;
    if (!c.ramp) c.dur = (m.duration - c.in) / c.speed;
    else crop(c, 0, whenOf(c, m.duration) ?? c.dur);
  }

  addFx(type: string, p: Record<string, number> = {}, at?: string) {
    const make = (): Fx => ({ id: newId(), type, on: true, p: { ...defaults(type), ...p }, at: fxType(type)?.hits ? (at ?? "start") : undefined });
    if (!this.chosen.some((c) => this.trackOf(c)?.kind === "video")) return this.say("Select a clip first");
    this.change((c) => {
      // one color and one vignette are enough: a second replaces the first
      const same = c.fx.find((f) => f.type === type && !fxType(type)?.hits);
      if (same) same.p = make().p; else c.fx.push(make());
    }, "video");
  }

  /** Sets the style of every transition the selected clips take part in at their start; without an overlap one is made. */
  setTransition(id: string, len = 0.4) {
    const picked = this.chosen.filter((c) => this.trackOf(c)?.kind === "video");
    if (!picked.length) return this.say("Select the clip the transition should lead into");
    let made = 0;
    this.edit((p) => {
      for (const s of picked) {
        const c = p.events.find((e) => e.id === s.id)!;
        c.trans = id;
        if ((this.overlaps.get(c.id)?.before ?? 0) > 0) { made++; continue; }
        const prev = p.events.filter((e) => e.track === c.track && e.id !== c.id && Math.abs(end(e) - c.start) < 0.02)[0];
        if (!prev) continue;
        made++;
        // both clips reach into each other: the earlier one longer when its file has more, else this one starts sooner
        const m = prev.media ? this.media.get(prev.media) : undefined;
        const more = !m || m.kind === "image" ? len : (m.duration - srcEnd(prev)) / Math.max(0.05, prev.speed);
        const extend = clamp(more, 0, len);
        for (const e of p.events) if (e.id === prev.id || (e.link && e.link === prev.link)) e.dur += extend;
        const early = Math.min(len - extend, c.in / Math.max(0.05, c.speed));
        if (early > 0.01) for (const e of p.events) if (e.id === c.id || (e.link && e.link === c.link)) { const x = end(e); e.in = Math.max(0, e.in - early * e.speed); e.start -= early; e.dur = x - e.start; }
      }
    });
    if (!made) this.say("Put the clip right after another one first");
  }

  addMarker(at = this.time) {
    this.edit((p) => {
      const near = p.markers.findIndex((m) => Math.abs(m.t - at) < 0.02);
      if (near >= 0) p.markers.splice(near, 1); else p.markers.push({ t: at, label: "" });
      p.markers.sort((a, b) => a.t - b.t);
    });
  }

  async markBeats(m: Media, every = 1) {
    const r = await this.try(() => call<{ bpm: number; beats: number[] }>("beats", { path: m.path }));
    if (!r?.beats.length) return this.say("No steady beat found in this song");
    const clips = this.project.events.filter((e) => e.media === m.id && this.trackOf(e)?.kind === "audio");
    const times = clips.flatMap((c) => r.beats.filter((_, i) => i % every === 0).map((b) => whenOf(c, b)).filter((t): t is number => t !== null).map((t) => t + c.start));
    this.edit((p) => {
      p.markers = [...p.markers.filter((x) => x.label !== "beat"), ...(clips.length ? times : r.beats).map((t) => ({ t, label: "beat" }))].sort((a, b) => a.t - b.t);
    });
    this.say(`${Math.round(r.bpm)} beats a minute, ${times.length} marked`);
  }

  /** "Sync hits to the beat": every gameplay clip (or the selected ones) gets its hits on beats of the song. */
  async syncHits(o: { every: number; stretch: boolean }) {
    const p = this.project;
    const kindOf = (c: Clip) => (c.kind === "media" ? this.media.get(c.media!)?.kind : undefined);
    const play = (c: Clip) => { const t = this.trackOf(c); return t?.kind === "video" && !t.lock && ["replay", "video"].includes(kindOf(c) ?? ""); };
    const picked = this.chosen.filter(play), clips = picked.length ? picked : p.events.filter(play);
    if (!clips.length) return this.say("Put your gameplay on the timeline first", true);
    const songs = p.events.filter((c) => kindOf(c) === "audio" && !this.trackOf(c)?.mute);
    const own = p.markers.filter((m) => m.label !== "beat").map((m) => m.t);

    await this.try(async () => {
      let beats: number[] = [], first = "";
      const heard = new Map<string, { beats: number[]; steady: boolean }>();
      for (const c of songs) {
        const m = this.media.get(c.media!)!;
        if (!heard.has(m.id)) heard.set(m.id, await call<{ beats: number[]; steady: boolean }>("beats", { path: m.path }));
        const r = heard.get(m.id)!;
        first ||= m.name;
        if (r.steady) beats.push(...r.beats.filter((_, i) => i % o.every === 0).map((b) => whenOf(c, b)).filter((t): t is number => t !== null).map((t) => t + c.start));
      }
      const fromSong = beats.length > 1;
      // a song without a clear beat, or none: the marks somebody set by hand
      if (!fromSong) beats = own;
      if (beats.length < 2) {
        throw songs.length
          ? `No steady beat was found in ${first}. Set marks on the beats yourself with M while it plays, then try again`
          : "There is no song on the timeline. Drop one on a sound track, or set marks yourself with M";
      }
      beats = [...new Set(beats)].sort((a, b) => a - b);

      const hits = new Map<string, Hit[]>();
      let sound = false;
      for (const c of clips) {
        const m = this.media.get(c.media!)!;
        if (hits.has(m.id)) continue;
        if (m.kind === "video" && !m.audio) { hits.set(m.id, []); continue; }
        const r = await call<{ from: string; hits: Hit[] }>("hits", { path: m.path, id: this.readyOf(c)?.url ? this.readyOf(c)!.id : undefined });
        hits.set(m.id, r.hits);
        if (r.from === "sound") sound = true;
      }
      if (![...hits.values()].some((h) => h.length)) throw "No hits were found in these clips";

      const next = structuredClone(this.project);
      const r = syncHits(next, beats, hits, { only: picked.map((c) => c.id), stretch: o.stretch });
      if (!r.clips) throw r.missed ? "No hit is close enough to a beat to move it there" : "None of the clips shows a hit. Move or trim them so that one is in the picture";
      this.edit((q) => {
        q.events = next.events;
        if (fromSong) q.markers = [...q.markers.filter((x) => x.label !== "beat"), ...beats.map((t) => ({ t, label: "beat" }))].sort((a, b) => a.t - b.t);
      });
      const many = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
      this.say(`${r.onBeat} of ${many(r.hits, "hit")} in ${many(r.clips, "clip")} ${r.onBeat === 1 ? "is" : "are"} on the beat${sound ? ", found by their sound" : ""}${r.empty ? `. ${many(r.empty, "clip")} without a hit stayed` : ""}`);
    });
  }

  seek(t: number) {
    const f = this.project.fps;
    this.time = Math.max(0, Math.round(t * f) / f);
  }
}

/** Moves everything after a removed stretch to the left, unless something still lies in it. */
export function closeGap(p: Project, a: number, b: number) {
  const locked = new Set(p.tracks.filter((t) => t.lock).map((t) => t.id));
  const free = p.events.filter((e) => !locked.has(e.track));
  const still = free.filter((e) => e.start < b - 0.001 && end(e) > a + 0.001);
  const from = Math.max(a, ...still.filter((e) => e.start < a).map((e) => Math.min(b, end(e))));
  if (still.some((e) => e.start >= a) || b - from < 0.001) return;
  for (const e of free) if (e.start >= b - 0.001) e.start = Math.max(0, e.start - (b - from));
  p.markers = p.markers.filter((m) => m.t < from || m.t >= b).map((m) => (m.t >= b ? { ...m, t: m.t - (b - from) } : m));
}

/** Moves the start of a clip; its end stays. */
export function trimStart(c: Clip, at: number) {
  crop(c, at - c.start, c.dur);
}

export const ed = new Store();

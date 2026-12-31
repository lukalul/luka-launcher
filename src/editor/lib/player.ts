// Plays the timeline: keeps a <video> for every picture that is on screen or about to be, an <audio> for every sound,
// all following one clock, and paints each frame with the numbers from frame.ts.
import { ed } from "./store.svelte";
import type { Clip } from "./types";
import { end, heard, loudness, ROW, speedAt, srcAt, stacked, T, write } from "./frame";
import type { Growing } from "./growing";
import { drawText, textKey } from "./text";
import { Painter, type Texture } from "./gl";

interface Pic {
  el?: HTMLVideoElement;
  img?: HTMLImageElement;
  tex?: Texture;
  key: string;
  /** the source moment the texture shows */
  shows: number;
  used: number;
  want: number;
  /** a picture arrived that was not taken yet (true without requestVideoFrameCallback: then the time decides) */
  fresh: boolean;
  /** stops feeding a video whose file is still being written */
  stop?: () => void;
}

interface Snd {
  el: HTMLAudioElement;
  gain: GainNode;
  key: string;
  used: number;
}

const AHEAD = 1.2;

/** On Linux the decoders are packages of their own; without them the picture stays black. */
function cannotPlay(el: HTMLMediaElement) {
  const code = el.error?.code;
  if (ed.hello?.linux && (code === MediaError.MEDIA_ERR_DECODE || code === MediaError.MEDIA_ERR_SRC_NOT_SUPPORTED)) ed.noVideo = true;
}

export class Player {
  private painter?: Painter;
  private pics = new Map<string, Pic>();
  private snds = new Map<string, Snd>();
  private audio?: AudioContext;
  private master?: GainNode;
  private meters: AnalyserNode[] = [];
  private row = new Float32Array(ROW);
  private anchor = { at: 0, time: 0 };
  private wasPlaying = false;
  private frameId = 0;
  private dirty = true;
  private lastDrawn = "";
  /** how large the preview is drawn, in pixels of its canvas */
  scale = 1;
  levels: [number, number] = [0, 0];
  onlevels?: (l: [number, number]) => void;

  attach(canvas: HTMLCanvasElement) {
    this.painter = new Painter(canvas);
    ed.shoot = () => {
      const c = document.createElement("canvas"), g = c.getContext("2d", { willReadFrequently: true })!;
      c.width = 384; c.height = 216;
      const k = Math.max(c.width / canvas.width, c.height / canvas.height);
      g.drawImage(canvas, (c.width - canvas.width * k) / 2, (c.height - canvas.height * k) / 2, canvas.width * k, canvas.height * k);
      const px = g.getImageData(0, 0, c.width, c.height).data;
      let sum = 0;
      for (let i = 0; i < px.length; i += 64) sum += px[i] + px[i + 1] + px[i + 2];
      return sum / (px.length / 64) > 24 ? c.toDataURL("image/jpeg", 0.8) : undefined;
    };
    const loop = () => {
      this.frameId = requestAnimationFrame(loop);
      this.tick();
    };
    loop();
  }

  detach() {
    cancelAnimationFrame(this.frameId);
    for (const id of [...this.pics.keys()]) this.dropPic(id);
    for (const id of [...this.snds.keys()]) this.dropSnd(id);
    void this.audio?.close();
    this.audio = undefined;
  }

  touch() {
    this.dirty = true;
  }

  private sound(): AudioContext {
    if (!this.audio) {
      this.audio = new AudioContext({ sampleRate: 48000, latencyHint: "interactive" });
      this.master = this.audio.createGain();
      const soft = this.audio.createDynamicsCompressor();
      Object.assign(soft.threshold, { value: -1.5 });
      Object.assign(soft.ratio, { value: 20 });
      Object.assign(soft.attack, { value: 0.001 });
      Object.assign(soft.release, { value: 0.08 });
      Object.assign(soft.knee, { value: 0 });
      this.master.connect(soft).connect(this.audio.destination);
      const split = this.audio.createChannelSplitter(2);
      this.master.connect(split);
      this.meters = [0, 1].map((i) => { const a = this.audio!.createAnalyser(); a.fftSize = 1024; split.connect(a, i); return a; });
    }
    if (this.audio.state === "suspended") void this.audio.resume();
    return this.audio;
  }

  private tick() {
    const p = ed.project;
    if (ed.playing && !this.wasPlaying) {
      this.sound();
      const stop = ed.length;
      if (ed.time >= stop - 0.02) ed.time = p.loop.on && p.loop.b > p.loop.a ? p.loop.a : 0;
      this.anchor = { at: performance.now(), time: ed.time };
    }
    if (ed.playing) {
      let t = this.anchor.time + (performance.now() - this.anchor.at) / 1000;
      const loop = p.loop.on && p.loop.b > p.loop.a + 0.05;
      if (loop && t >= p.loop.b && this.anchor.time < p.loop.b) {
        t = p.loop.a;
        this.anchor = { at: performance.now(), time: t };
      } else if (t >= ed.length) {
        t = ed.length;
        ed.playing = false;
      }
      ed.time = t;
    }
    if (this.wasPlaying && !ed.playing) for (const s of this.snds.values()) s.el.pause();
    this.wasPlaying = ed.playing;
    this.draw();
    this.playSounds();
    this.measure();
  }

  /** The playhead was moved by hand while playing: go on from there. */
  jumped() {
    this.anchor = { at: performance.now(), time: ed.time };
  }

  private draw() {
    const painter = this.painter;
    if (!painter) return;
    const p = ed.project, now = performance.now();
    const t = Math.floor(ed.time * p.fps + 0.001) / p.fps;
    const media = ed.media, over = ed.overlaps;
    const list = stacked(p);
    painter.size(Math.max(2, Math.round(p.width * this.scale)), Math.max(2, Math.round(p.height * this.scale)));
    let moving = ed.playing || this.dirty;
    const active: Clip[] = [];
    for (const c of list) {
      const on = t >= c.start - 1e-6 && t < end(c) - 1e-6;
      // what comes next is opened early and waits at its first picture
      const soon = !on && ed.playing && c.start > t && c.start - t < AHEAD;
      if (!on && !soon) continue;
      const pic = this.pic(c, on ? t - c.start : 0);
      if (!pic) continue;
      pic.used = now;
      if (pic.el) {
        // the picture that arrived is taken before the next place is asked for: a playhead that keeps moving would
        // otherwise start the next seek every time and never show anything
        if (on && this.take(pic)) moving = true;
        this.follow(pic, c, on ? t - c.start : 0, on && ed.playing);
      }
      if (on) active.push(c);
    }
    for (const [id, pic] of this.pics) if (now - pic.used > (ed.playing ? 400 : 4000)) this.dropPic(id);

    const stamp = `${t}|${painter.canvas.width}`;
    if (!moving && stamp === this.lastDrawn) return;
    this.lastDrawn = stamp;
    this.dirty = false;
    painter.clear();
    for (const c of active) {
      const pic = this.pics.get(c.id)!;
      if (!pic.tex) continue;
      write(p, c, over.get(c.id)!, t - c.start, c.media ? media.get(c.media) : undefined, this.row);
      painter.draw(pic.tex, this.row);
    }
  }

  /** Puts the video's newest picture into its texture; false when it is there already. */
  private take(pic: Pic): boolean {
    const v = pic.el!;
    if (v.readyState < 2 || (v.seeking && pic.tex) || (pic.tex && (!pic.fresh || v.currentTime === pic.shows))) return false;
    pic.tex = this.painter!.upload(pic.tex, v, v.videoWidth, v.videoHeight);
    pic.shows = v.currentTime;
    pic.fresh = !("requestVideoFrameCallback" in v);
    return true;
  }

  private pic(c: Clip, local: number): Pic | undefined {
    const have = this.pics.get(c.id);
    let key = "", growing: Growing | undefined;
    if (c.kind === "text") key = textKey(ed.project, c);
    else if (c.kind === "solid") key = c.color ?? "#000000";
    else {
      const m = ed.media.get(c.media!);
      if (!m?.picture) return;
      const r = ed.readyOf(c);
      key = r?.url ?? "";
      if (!key && r?.growing?.has(srcAt(c, local))) {
        growing = r.growing;
        key = `growing ${r.id}`;
      }
      if (!key) return;
    }
    if (have?.key === key) return have;
    const pic: Pic = { key, shows: -1, used: performance.now(), want: -1, fresh: true };
    if (have?.el && c.kind === "media") {
      // the finished copy takes over from the growing one: the last picture stays until the first new one
      pic.tex = have.tex;
      have.tex = undefined;
    }
    if (have) this.dropPic(c.id);
    if (c.kind === "text") {
      const canvas = drawText(ed.project, c);
      pic.tex = this.painter!.upload(undefined, canvas, canvas.width, canvas.height);
    } else if (c.kind === "solid") pic.tex = this.painter!.solid(undefined, key);
    else if (ed.media.get(c.media!)!.kind === "image") {
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.onload = () => {
        pic.tex = this.painter!.upload(undefined, img, img.naturalWidth, img.naturalHeight);
        this.dirty = true;
      };
      img.src = key;
      pic.img = img;
    } else {
      const v = document.createElement("video");
      v.crossOrigin = "anonymous";
      v.muted = true;
      v.preload = "auto";
      v.playsInline = true;
      v.disableRemotePlayback = true;
      if (growing) pic.stop = growing.play(v);
      else v.src = key;
      v.onseeked = v.onloadeddata = () => (this.dirty = pic.fresh = true);
      if ("requestVideoFrameCallback" in v) {
        const arrived = () => {
          this.dirty = pic.fresh = true;
          pic.shows = -1; // it may come a moment after the time already changed
          if (this.pics.get(c.id) === pic) v.requestVideoFrameCallback(arrived);
        };
        v.requestVideoFrameCallback(arrived);
      }
      v.onerror = () => this.pics.get(c.id) === pic && cannotPlay(v);
      pic.el = v;
    }
    this.pics.set(c.id, pic);
    this.dirty = true;
    return pic;
  }

  /** Keeps a video at the clip's place. */
  private follow(pic: Pic, c: Clip, local: number, run: boolean) {
    const v = pic.el!;
    if (v.readyState < 1) return;
    const want = Math.min(srcAt(c, local) + 0.002, Math.max(0, v.duration - 0.005));
    if (run) {
      const rate = Math.min(16, Math.max(0.0625, speedAt(c, local)));
      const off = v.currentTime - want;
      if (Math.abs(off) > 0.18 * Math.max(1, rate) && !v.seeking) v.currentTime = want;
      // small differences are walked off instead of jumped
      v.playbackRate = Math.min(16, Math.max(0.0625, rate * (Math.abs(off) > 0.02 ? 1 - Math.max(-0.12, Math.min(0.12, off / Math.max(1, rate))) : 1)));
      if (v.paused) void v.play().catch(() => {});
    } else {
      if (!v.paused) v.pause();
      // one seek at a time: while scrubbing, the newest place is taken when the last one arrived
      if (Math.abs(want - pic.want) > 0.0005 && !v.seeking) {
        pic.want = want;
        v.currentTime = want;
      }
    }
  }

  private dropPic(id: string) {
    const pic = this.pics.get(id);
    if (!pic) return;
    pic.stop?.();
    if (pic.el) {
      pic.el.pause();
      pic.el.removeAttribute("src");
      pic.el.load();
    }
    if (pic.tex) this.painter?.drop(pic.tex);
    this.pics.delete(id);
  }

  private playSounds() {
    const p = ed.project, t = ed.time, now = performance.now();
    if (!ed.playing) return;
    const on = heard(p, "audio");
    for (const c of p.events) {
      if (!on.has(c.track) || t >= end(c) || c.start - t > AHEAD) continue;
      const url = ed.media.get(c.media ?? "")?.audio ? ed.readyOf(c)?.url : undefined;
      if (!url) continue;
      let s = this.snds.get(c.id);
      if (s && s.key !== url) {
        this.dropSnd(c.id);
        s = undefined;
      }
      if (!s) {
        const el = new Audio();
        el.crossOrigin = "anonymous";
        el.preload = "auto";
        el.src = url;
        el.onerror = () => this.snds.get(c.id)?.el === el && cannotPlay(el);
        const gain = this.sound().createGain();
        gain.gain.value = 0;
        this.audio!.createMediaElementSource(el).connect(gain).connect(this.master!);
        this.snds.set(c.id, (s = { el, gain, key: url, used: now }));
      }
      s.used = now;
      if (s.el.readyState < 1) continue;
      const local = t - c.start;
      const rate = Math.min(16, Math.max(0.0625, speedAt(c, Math.max(0, local))));
      const want = srcAt(c, Math.max(0, local));
      const late = (this.audio!.outputLatency || 0) * rate;
      if (local < 0) {
        if (!s.el.paused) s.el.pause();
        if (Math.abs(s.el.currentTime - want) > 0.01 && !s.el.seeking) s.el.currentTime = want;
        continue;
      }
      s.el.preservesPitch = !c.ramp;
      if (s.el.playbackRate !== rate) s.el.playbackRate = rate;
      if (s.el.paused) {
        s.el.currentTime = want;
        void s.el.play().catch(() => {});
      } else if (Math.abs(s.el.currentTime - late - want) > 0.12 * Math.max(1, rate) && !s.el.seeking) s.el.currentTime = want + late;
      s.gain.gain.setTargetAtTime(loudness(p, c, ed.overlaps.get(c.id)!, ed.trackOf(c), local), this.audio!.currentTime, 0.008);
    }
    for (const [id, s] of this.snds) if (now - s.used > 60) this.dropSnd(id);
  }

  private dropSnd(id: string) {
    const s = this.snds.get(id);
    if (!s) return;
    s.el.pause();
    s.gain.disconnect();
    s.el.removeAttribute("src");
    s.el.load();
    this.snds.delete(id);
  }

  private measure() {
    if (!this.onlevels) return;
    const next = this.meters.map((a, i) => {
      if (!ed.playing) return this.levels[i] * 0.85 < 0.002 ? 0 : this.levels[i] * 0.85;
      const d = new Float32Array(a.fftSize);
      a.getFloatTimeDomainData(d);
      let m = 0;
      for (const x of d) m = Math.max(m, Math.abs(x));
      return Math.max(m, this.levels[i] * 0.92);
    }) as [number, number];
    if (next.length === 2 && (next[0] !== this.levels[0] || next[1] !== this.levels[1])) this.onlevels((this.levels = next));
  }

  /** The picture on screen, for project covers and tests. */
  snapshot(width = 320): string {
    const src = this.painter!.canvas;
    const c = document.createElement("canvas");
    c.width = width;
    c.height = Math.round((width * src.height) / src.width);
    c.getContext("2d")!.drawImage(src, 0, 0, c.width, c.height);
    return c.toDataURL("image/jpeg", 0.7);
  }
}

export const player = new Player();

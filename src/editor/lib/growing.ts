// A preview copy that is still being written, played as far as it is there: the hidden game writes it in small pieces
// that each start with a whole picture, and a video gets the pieces around its own place through a MediaSource.
import { call } from "./bridge";

interface Pieces {
  init: number;
  codec: string;
  scale: number;
  list: [at: number, bytes: number, start: number][];
  next: number;
}

/** Seconds a video keeps before and after its place, and how much it is given at once. */
const BEHIND = 8, AHEAD = 25, STEP = 4 << 20;

export class Growing {
  /** the recording can be shown up to this second */
  until = 0;
  codec = "";
  private init = 0;
  private list: Pieces["list"] = [];
  private from = 0;
  private scale = 0;
  private timer = 0;
  private over = false;
  private heard = new Set<() => void>();
  private plays = false;

  constructor(private id: string, private url: string, private duration: number) {
    if ("MediaSource" in window) void this.look();
  }

  end() {
    this.over = true;
    clearTimeout(this.timer);
    this.heard.clear();
  }

  private async look() {
    try {
      const p = await call<Pieces>("pieces", { id: this.id, from: this.from, scale: this.scale });
      if (this.over) return;
      if (p.next < this.from) throw 0;
      if (p.init) [this.init, this.codec, this.scale] = [p.init, p.codec, p.scale];
      if (p.init) this.plays = p.codec !== "" && MediaSource.isTypeSupported(`video/mp4; codecs="${p.codec}"`);
      this.from = p.next;
      if (p.list.length) {
        this.list.push(...p.list);
        // the newest piece says where it starts, the ones before it end there
        this.until = this.list[this.list.length - 1][2];
        for (const f of this.heard) f();
      }
    } catch {
      // not there yet; a job that starts over writes a new file
    }
    if (!this.over) this.timer = window.setTimeout(() => void this.look(), this.list.length ? 250 : 120);
  }

  /** Whether this second (and a little after it) is there. */
  has = (t: number) => this.plays && t + 0.05 < this.until;

  private async bytes(from: number, count: number): Promise<ArrayBuffer | null> {
    const r = await fetch(this.url, { headers: { Range: `bytes=${from}-${from + count - 1}` } }).catch(() => null);
    if (!r?.ok) return null;
    const b = await r.arrayBuffer();
    return b.byteLength === count ? b : null;
  }

  /** Feeds a video from here on; the answer stops it. */
  play(v: HTMLVideoElement): () => void {
    const source = new MediaSource(), address = URL.createObjectURL(source);
    let buffer: SourceBuffer | undefined, busy = false, stopped = false;
    const settled = () => new Promise<void>((ok) => buffer!.addEventListener("updateend", () => ok(), { once: true }));
    const given = (t: number) => {
      for (let i = 0; i < v.buffered.length; i++) if (v.buffered.start(i) <= t + 0.03 && v.buffered.end(i) > t + 0.03) return true;
      return false;
    };
    const feed = async () => {
      if (busy || stopped || !buffer || source.readyState !== "open") return;
      busy = true;
      try {
        for (;;) {
          const t = v.currentTime;
          let i = this.list.findIndex((p, n) => (this.list[n + 1]?.[2] ?? p[2] + 0.2) > t && !given(p[2] + 0.01));
          if (i < 0 || this.list[i][2] > t + AHEAD) break;
          const first = this.list[i];
          let bytes = 0;
          // pieces lie one after another in the file: as many as one step takes, up to the next one that is there already
          for (; i < this.list.length && bytes < STEP && this.list[i][2] <= t + AHEAD && (bytes === 0 || !given(this.list[i][2] + 0.01)); i++) bytes += this.list[i][1];
          const b = await this.bytes(first[0], bytes);
          if (!b || stopped || source.readyState !== "open") break;
          if (t - BEHIND > 0 && v.buffered.length && v.buffered.start(0) < t - BEHIND - 4) {
            buffer.remove(0, t - BEHIND);
            await settled();
          }
          const far = t + AHEAD * 2;
          if (v.buffered.length && v.buffered.end(v.buffered.length - 1) > far + 4) {
            buffer.remove(far, Infinity);
            await settled();
          }
          buffer.appendBuffer(b);
          await settled();
        }
      } catch {
        // the video was taken away, or its buffer is full: the next look goes on
      }
      busy = false;
    };
    source.onsourceopen = async () => {
      URL.revokeObjectURL(address);
      const start = await this.bytes(0, this.init);
      if (!start || stopped || source.readyState !== "open") return;
      buffer = source.addSourceBuffer(`video/mp4; codecs="${this.codec}"`);
      source.duration = this.duration;
      buffer.appendBuffer(start);
      await settled();
      void feed();
    };
    const again = () => void feed();
    this.heard.add(again);
    v.addEventListener("seeking", again);
    v.addEventListener("timeupdate", again);
    v.src = address;
    return () => {
      stopped = true;
      this.heard.delete(again);
      v.removeEventListener("seeking", again);
      v.removeEventListener("timeupdate", again);
    };
  }
}

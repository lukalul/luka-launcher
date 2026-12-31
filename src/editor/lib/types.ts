// The project file. Times are seconds; positions are fractions of the frame, 0 = the middle.
export interface Kill {
  t: number;
  victim: string;
}

export interface Media {
  id: string;
  kind: "replay" | "video" | "audio" | "image";
  path: string;
  name: string;
  duration: number;
  width: number;
  height: number;
  fps: number;
  audio: boolean;
  picture: boolean;
  mc?: string;
  player?: string;
  kills: Kill[];
}

export interface Track {
  id: string;
  kind: "video" | "audio";
  name: string;
  mute: boolean;
  solo: boolean;
  lock: boolean;
  gain: number;
  h: number;
}

export type Prop = "x" | "y" | "scale" | "rot" | "opacity";

export interface Key {
  /** seconds from the start of the clip */
  t: number;
  v: number;
  /** how it moves on to the next one */
  ease: "linear" | "smooth" | "hold";
}

export interface Fx {
  id: string;
  type: string;
  on: boolean;
  p: Record<string, number>;
  /** when it happens, for effects that hit: start, kills, markers or beats */
  at?: string;
}

export interface TextSpec {
  text: string;
  font: string;
  size: number;
  bold: boolean;
  italic: boolean;
  color: string;
  stroke: number;
  strokeColor: string;
  shadow: number;
  box: number;
  boxColor: string;
  align: "left" | "center" | "right";
  spacing: number;
}

/** What is different about one player; a missing part is as recorded. */
export interface Change {
  /** the name in the recording */
  who: string;
  /** the name shown instead, with & color codes */
  name?: string;
  /** a picture in the editor's skins folder */
  skin?: string;
  /** where that skin came from, for the panel only */
  from?: string;
  /** arm width of the new skin; missing = read from the picture */
  slim?: boolean;
  hide?: boolean;
}

export interface Cast {
  people: Change[];
  /** whole groups that are not drawn: players (never the recording one), mobs, items */
  hide: string[];
}

export interface Clip {
  id: string;
  track: string;
  kind: "media" | "text" | "solid";
  media?: string;
  start: number;
  dur: number;
  /** where in the source the clip begins */
  in: number;
  speed: number;
  /** speed ramp: position in the clip 0..1 and the speed there; replaces `speed` */
  ramp?: { t: number; v: number }[];
  fadeIn: number;
  fadeOut: number;
  /** how this clip takes over from the one it overlaps */
  trans: string;
  gain: number;
  opacity: number;
  x: number;
  y: number;
  scale: number;
  rot: number;
  fit: "fit" | "fill";
  flip: boolean;
  blend: number;
  keys?: Partial<Record<Prop, Key[]>>;
  fx: Fx[];
  text?: TextSpec;
  color?: string;
  animIn: string;
  animOut: string;
  animLen: number;
  /** clips with the same number move, split and go together */
  link?: string;
  /** replay look: hide.hud, look.fov ... (SubFrame render job words) */
  look?: Record<string, string>;
  /** players of the recording who look different in this clip */
  cast?: Cast;
}

export interface Marker {
  t: number;
  label: string;
}

export interface Project {
  v: 1;
  width: number;
  height: number;
  fps: number;
  /** motion blur of recordings: pictures per frame (1 = off) and how strong */
  blur: { frames: number; amount: number };
  gain: number;
  media: Media[];
  tracks: Track[];
  events: Clip[];
  markers: Marker[];
  loop: { a: number; b: number; on: boolean };
  cover?: string;
}

let last = 0;
export function newId(): string {
  last = Math.max(last + 1, Date.now());
  return last.toString(36);
}

export function newTrack(kind: "video" | "audio", name: string, h = kind === "video" ? 72 : 54): Track {
  return { id: newId(), kind, name, mute: false, solo: false, lock: false, gain: 1, h };
}

export function newProject(width = 1920, height = 1080, fps = 60): Project {
  return {
    v: 1,
    width,
    height,
    fps,
    blur: { frames: 1, amount: 1 },
    gain: 1,
    media: [],
    tracks: [newTrack("video", "Text", 50), newTrack("video", "Video"), newTrack("audio", "Game sound"), newTrack("audio", "Music")],
    events: [],
    markers: [],
    loop: { a: 0, b: 0, on: false },
  };
}

export function newClip(track: string, over: Partial<Clip>): Clip {
  return {
    id: newId(),
    track,
    kind: "media",
    start: 0,
    dur: 1,
    in: 0,
    speed: 1,
    fadeIn: 0,
    fadeOut: 0,
    trans: "fade",
    gain: 1,
    opacity: 1,
    x: 0,
    y: 0,
    scale: 1,
    rot: 0,
    fit: "fit",
    flip: false,
    blend: 0,
    fx: [],
    animIn: "none",
    animOut: "none",
    animLen: 0.35,
    ...over,
  };
}

export const TEXT: TextSpec = {
  text: "Your text",
  font: "Inter Variable",
  size: 0.12,
  bold: true,
  italic: false,
  color: "#ffffff",
  stroke: 0.08,
  strokeColor: "#000000",
  shadow: 0.35,
  box: 0,
  boxColor: "#000000",
  align: "center",
  spacing: 0,
};

/** Projects of earlier versions of the editor get what was added since. */
export function complete(p: Project): Project {
  const base = newProject();
  return {
    ...base,
    ...p,
    blur: { ...base.blur, ...p.blur },
    loop: { ...base.loop, ...p.loop },
    media: (p.media ?? []).map((m) => ({ ...m, kills: m.kills ?? [] })),
    tracks: p.tracks?.length ? p.tracks : base.tracks,
    events: (p.events ?? []).map((e) => ({ ...newClip(e.track, {}), ...e, fx: e.fx ?? [], text: e.text ? { ...TEXT, ...e.text } : undefined })),
    markers: p.markers ?? [],
  };
}

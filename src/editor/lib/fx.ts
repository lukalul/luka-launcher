// Every effect, transition and text animation the editor knows, with its knobs. `frame.ts` turns them into numbers.
export interface Knob {
  key: string;
  label: string;
  min: number;
  max: number;
  def: number;
  step: number;
  /** shown as a percentage, seconds, or a plain number */
  unit?: "%" | "s" | "";
}

export interface FxType {
  type: string;
  name: string;
  hint: string;
  knobs: Knob[];
  /** happens at moments (start, kills, markers) instead of all the time */
  hits?: boolean;
}

const pct = (key: string, label: string, def: number, min = 0, max = 1, step = 0.01): Knob => ({ key, label, min, max, def, step, unit: "%" });

export const FX: FxType[] = [
  {
    type: "color",
    name: "Color",
    hint: "Brightness, contrast, saturation, warmth",
    knobs: [pct("bright", "Brightness", 0, -0.5, 0.5), pct("contrast", "Contrast", 1, 0, 2), pct("sat", "Saturation", 1, 0, 2), pct("warm", "Warmth", 0, -1, 1), pct("tint", "Tint", 0, -1, 1), pct("fade", "Faded blacks", 0, 0, 0.5)],
  },
  { type: "punch", name: "Zoom punch", hint: "A quick zoom that settles", hits: true, knobs: [pct("amount", "Strength", 0.18, 0, 1), { key: "len", label: "Length", min: 0.05, max: 2, def: 0.35, step: 0.01, unit: "s" }] },
  { type: "shake", name: "Shake", hint: "Camera shake on every hit", hits: true, knobs: [pct("amount", "Strength", 0.35), { key: "speed", label: "Speed", min: 2, max: 40, def: 18, step: 1 }, { key: "len", label: "Length", min: 0.05, max: 3, def: 0.45, step: 0.01, unit: "s" }] },
  { type: "flash", name: "Flash", hint: "A short white flash", hits: true, knobs: [pct("amount", "Strength", 0.6), { key: "len", label: "Length", min: 0.03, max: 1.5, def: 0.25, step: 0.01, unit: "s" }] },
  { type: "split", name: "Color split", hint: "Red and blue drift apart", hits: true, knobs: [pct("amount", "Strength", 0.3), { key: "len", label: "Length", min: 0.05, max: 3, def: 0.4, step: 0.01, unit: "s" }] },
  { type: "drift", name: "Slow zoom", hint: "Moves in slowly over the whole clip", knobs: [pct("amount", "Zoom", 0.12, -0.5, 0.5)] },
  { type: "blur", name: "Blur", hint: "Soft picture", knobs: [pct("amount", "Strength", 0.2)] },
  { type: "vignette", name: "Vignette", hint: "Darker corners", knobs: [pct("amount", "Strength", 0.5)] },
  { type: "pixels", name: "Pixels", hint: "Big blocks", knobs: [{ key: "cells", label: "Blocks across", min: 8, max: 240, def: 80, step: 1 }] },
];

export const HITS = [
  { value: "start", label: "Clip start" },
  { value: "kills", label: "Kills" },
  { value: "markers", label: "Markers" },
  { value: "always", label: "Always" },
];

export const LOOKS: { name: string; p: Record<string, number> }[] = [
  { name: "Punchy", p: { bright: 0.01, contrast: 1.15, sat: 1.3, warm: 0.05, tint: 0, fade: 0 } },
  { name: "Cinematic", p: { bright: -0.02, contrast: 1.12, sat: 0.88, warm: 0.18, tint: 0.04, fade: 0.05 } },
  { name: "Cold", p: { bright: 0, contrast: 1.08, sat: 0.95, warm: -0.35, tint: 0, fade: 0.02 } },
  { name: "Warm", p: { bright: 0.01, contrast: 1.05, sat: 1.1, warm: 0.4, tint: 0, fade: 0 } },
  { name: "Faded", p: { bright: 0.02, contrast: 0.88, sat: 0.8, warm: 0.08, tint: 0, fade: 0.14 } },
  { name: "Night", p: { bright: 0.12, contrast: 1.12, sat: 1.08, warm: -0.08, tint: 0, fade: 0 } },
  { name: "Black and white", p: { bright: 0, contrast: 1.15, sat: 0, warm: 0, tint: 0, fade: 0 } },
];

export const TRANSITIONS: { id: string; name: string }[] = [
  { id: "fade", name: "Crossfade" },
  { id: "black", name: "Through black" },
  { id: "white", name: "Flash" },
  { id: "zoom", name: "Zoom through" },
  { id: "push", name: "Push" },
  { id: "slide", name: "Slide over" },
  { id: "spin", name: "Spin" },
  { id: "blur", name: "Blur" },
  { id: "glitch", name: "Glitch" },
  { id: "wipe-right", name: "Wipe right" },
  { id: "wipe-left", name: "Wipe left" },
  { id: "wipe-down", name: "Wipe down" },
  { id: "wipe-up", name: "Wipe up" },
  { id: "circle", name: "Circle" },
  { id: "diagonal", name: "Diagonal" },
  { id: "blinds", name: "Blinds" },
];

export const ANIMS: { id: string; name: string }[] = [
  { id: "none", name: "None" },
  { id: "fade", name: "Fade" },
  { id: "pop", name: "Pop" },
  { id: "up", name: "Slide up" },
  { id: "down", name: "Slide down" },
  { id: "left", name: "Slide left" },
  { id: "right", name: "Slide right" },
  { id: "zoom", name: "Zoom" },
  { id: "blur", name: "Blur" },
];

export const fxType = (type: string) => FX.find((f) => f.type === type);
export const defaults = (type: string) => Object.fromEntries((fxType(type)?.knobs ?? []).map((k) => [k.key, k.def]));

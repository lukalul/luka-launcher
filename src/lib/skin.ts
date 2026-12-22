// Skins for the head pictures and the standing character: the account's own from Mojang (Rust side, kept 6 hours), or
// a plain one drawn here, its colours from the account's UUID (offline accounts, or when Mojang cannot be reached).
import { api } from "./api";

const skins = new Map<string, Promise<string | null>>();

/** One request per account per launcher run. */
export function skinOf(uuid: string): Promise<string | null> {
  let p = skins.get(uuid);
  if (!p) {
    p = api.accountSkin(uuid).then((url) => (url ? withoutSolidHat(url) : null)).catch(() => null);
    skins.set(uuid, p);
  }
  return p;
}

/** Old skins without any see-through part have a solid block where the hat goes; the game leaves it out, so do we. */
export function withoutSolidHat(url: string): Promise<string | null> {
  return new Promise((done) => {
    const img = new Image();
    img.onerror = () => done(null);
    img.onload = () => {
      const canvas = document.createElement("canvas");
      canvas.width = img.width;
      canvas.height = img.height;
      const g = canvas.getContext("2d", { willReadFrequently: true })!;
      g.drawImage(img, 0, 0);
      const k = img.width / 64;
      const { data } = g.getImageData(32 * k, 0, 32 * k, 32 * k);
      for (let i = 3; i < data.length; i += 4) if (data[i] < 128) return done(url);
      g.clearRect(32 * k, 0, 32 * k, 16 * k);
      done(canvas.toDataURL());
    };
    img.src = url;
  });
}

const HAIR = ["#2f2219", "#4a2f1c", "#6b4527", "#23232b", "#8a6a3c", "#5a2b22"];
const SKIN = [
  ["#d7a57f", "#c08e69"],
  ["#c4936b", "#ad7d57"],
  ["#a8754f", "#91623f"],
  ["#7d5236", "#6a442b"],
];
const EYES = ["#4a6fb5", "#5b4332", "#3f7a5a", "#6a5aa8"];
const SHIRT = ["#4b3d78", "#37506e", "#3b5f52", "#6b3a4a", "#3d3d49", "#5a4a86"];
const LEGS = ["#23222d", "#2b2f45", "#33302c", "#1f2a2c"];

// H hair, S skin, s shade, W eye white, E iris, M mouth
const FACE = ["HHHHHHHH", "HHHHHHHH", "HSSSSSSH", "SSSSSSSS", "SWESSEWS", "SSSssSSS", "SSMMMMSS", "SSSSSSSS"];

function hash(text: string) {
  let h = 2166136261;
  for (const c of text) h = Math.imul(h ^ c.charCodeAt(0), 16777619);
  return h >>> 0;
}

function colours(seed: string) {
  const h = hash(seed);
  const [skin, shade] = SKIN[(h >>> 3) % SKIN.length];
  return { hair: HAIR[h % HAIR.length], skin, shade, eye: EYES[(h >>> 7) % EYES.length], shirt: SHIRT[(h >>> 11) % SHIRT.length], legs: LEGS[(h >>> 15) % LEGS.length] };
}

export function face(seed: string): { x: number; y: number; fill: string }[] {
  const c = colours(seed);
  const of: Record<string, string> = { H: c.hair, S: c.skin, s: c.shade, W: "#f2eee8", E: c.eye, M: c.shade };
  return FACE.flatMap((row, y) => [...row].map((k, x) => ({ x, y, fill: of[k] })));
}

/** A whole 64x64 skin in the same colours as `face`. */
export function drawnSkin(seed: string): HTMLCanvasElement {
  const c = colours(seed);
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 64;
  const g = canvas.getContext("2d")!;
  const box = (x: number, y: number, w: number, h: number, fill: string) => {
    g.fillStyle = fill;
    g.fillRect(x, y, w, h);
  };
  box(0, 8, 32, 8, c.skin);
  box(8, 0, 8, 8, c.hair);
  box(16, 0, 8, 8, c.shade);
  box(0, 8, 32, 3, c.hair);
  box(24, 8, 8, 8, c.hair);
  for (const p of face(seed)) box(8 + p.x, 8 + p.y, 1, 1, p.fill);
  box(16, 16, 24, 16, c.shirt);
  for (const [x, y] of [[40, 16], [32, 48]]) {
    box(x, y, 16, 16, c.skin);
    box(x, y, 16, 9, c.shirt);
  }
  for (const [x, y] of [[0, 16], [16, 48]]) {
    box(x, y, 16, 16, c.legs);
    box(x, y + 13, 16, 3, "#15141a");
  }
  return canvas;
}

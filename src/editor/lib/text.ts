// Text is drawn here once, at the size of the finished video, for the preview and for the export alike.
import type { Clip, Project } from "./types";

export const FONTS = ["Inter Variable", "Segoe UI", "Arial Black", "Impact", "Bahnschrift", "Trebuchet MS", "Georgia", "Consolas", "Comic Sans MS"];

export function drawText(p: Project, c: Clip): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = p.width;
  canvas.height = p.height;
  const g = canvas.getContext("2d")!;
  const s = c.text!;
  const unit = Math.min(p.width, p.height);
  const size = Math.max(4, s.size * unit);
  g.font = `${s.italic ? "italic " : ""}${s.bold ? 800 : 500} ${size}px "${s.font}", "Segoe UI", sans-serif`;
  g.letterSpacing = `${s.spacing * size}px`;
  g.textBaseline = "alphabetic";
  g.textAlign = s.align;
  g.lineJoin = "round";
  const lines = s.text.split("\n");
  const step = size * 1.18;
  const widest = Math.max(...lines.map((l) => g.measureText(l).width), 1);
  const cx = p.width / 2, top = p.height / 2 - (lines.length * step) / 2;
  const x = s.align === "left" ? cx - widest / 2 : s.align === "right" ? cx + widest / 2 : cx;
  if (s.box > 0) {
    const pad = size * 0.35;
    g.globalAlpha = s.box;
    g.fillStyle = s.boxColor;
    g.beginPath();
    g.roundRect(cx - widest / 2 - pad, top - pad * 0.5, widest + pad * 2, lines.length * step + pad, size * 0.18);
    g.fill();
    g.globalAlpha = 1;
  }
  lines.forEach((line, i) => {
    const y = top + step * i + size * 0.93;
    if (s.shadow > 0) {
      g.save();
      g.shadowColor = `rgba(0,0,0,${s.shadow})`;
      g.shadowBlur = size * 0.18;
      g.shadowOffsetY = size * 0.05;
      g.fillStyle = s.stroke > 0 ? s.strokeColor : s.color;
      g.fillText(line, x, y);
      g.restore();
    }
    if (s.stroke > 0) {
      g.strokeStyle = s.strokeColor;
      g.lineWidth = s.stroke * size * 2;
      g.strokeText(line, x, y);
    }
    g.fillStyle = s.color;
    g.fillText(line, x, y);
  });
  return canvas;
}

/** Changes when the drawn picture would. */
export const textKey = (p: Project, c: Clip) => `${p.width}x${p.height}|${JSON.stringify(c.text)}`;

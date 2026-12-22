<script lang="ts">
  // The account's character, standing in the picture on Play. Drawn with plain 2D canvas (no WebGL: it also works
  // where the window draws without the graphics card), and only again when the pointer moves: the head follows it.
  import { drawnSkin, skinOf } from "../lib/skin";
  import { reduced } from "../lib/motion";

  let { seed, microsoft = false }: { seed: string; microsoft?: boolean } = $props();

  const W = 300;
  const H = 430;
  /** One skin pixel in window pixels. */
  const PX = 12.4;
  let canvas: HTMLCanvasElement | undefined = $state();
  let shades: HTMLCanvasElement[] = [];
  let slim = false;
  let old = false;
  let yaw = 0;
  let pitch = 0;
  let queued = false;

  type V = [number, number, number];
  interface Part {
    at: V; // the corner with the smallest x, y, z
    size: V;
    uv: [number, number];
    over?: [number, number];
    grow?: number;
    pivot: V;
    turn: [number, number, number]; // x, y, z
    mirror?: boolean;
  }

  function parts(): Part[] {
    const aw = slim ? 3 : 4;
    const legL: [number, number] = old ? [0, 16] : [16, 48];
    const armL: [number, number] = old ? [40, 16] : [32, 48];
    // far side first: he is turned to the left, so his own left side is the near one
    return [
      { at: [-4 - aw, 12, -2], size: [aw, 12, 4], uv: [40, 16], over: old ? undefined : [40, 32], pivot: [-5, 22, 0], turn: [-0.14, 0, -0.05] },
      { at: [-4, 0, -2], size: [4, 12, 4], uv: [0, 16], over: old ? undefined : [0, 32], pivot: [-2, 12, 0], turn: [0.1, 0, -0.02] },
      { at: [0, 0, -2], size: [4, 12, 4], uv: legL, over: old ? undefined : [0, 48], pivot: [2, 12, 0], turn: [-0.1, 0, 0.02], mirror: old },
      { at: [-4, 12, -2], size: [8, 12, 4], uv: [16, 16], over: old ? undefined : [16, 32], pivot: [0, 12, 0], turn: [0, 0, 0] },
      { at: [4, 12, -2], size: [aw, 12, 4], uv: armL, over: old ? undefined : [48, 48], pivot: [5, 22, 0], turn: [0.12, 0, 0.05], mirror: old },
      { at: [-4, 24, -4], size: [8, 8, 8], uv: [0, 0], over: [32, 0], grow: 0.5, pivot: [0, 24, 0], turn: [pitch, yaw, 0] },
    ];
  }

  const BODY = -0.46;
  const TILT = 0.1;

  function spin([x, y, z]: V, [ax, ay, az]: [number, number, number]): V {
    let c = Math.cos(az), s = Math.sin(az);
    [x, y] = [x * c - y * s, x * s + y * c];
    c = Math.cos(ax); s = Math.sin(ax);
    [y, z] = [y * c - z * s, y * s + z * c];
    c = Math.cos(ay); s = Math.sin(ay);
    return [x * c + z * s, y, z * c - x * s];
  }

  /** Model space to the canvas: x right, y down, z towards the viewer. */
  function place(p: V, part: Part): V {
    const [px, py, pz] = part.pivot;
    let q = spin([p[0] - px, p[1] - py, p[2] - pz], part.turn);
    q = spin([q[0] + px, q[1] + py, q[2] + pz], [0, BODY, 0]);
    q = spin(q, [TILT, 0, 0]);
    return [W / 2 + q[0] * PX, H - 26 - q[1] * PX, q[2]];
  }

  function box(g: CanvasRenderingContext2D, part: Part, uv: [number, number], grow: number) {
    const [w, h, d] = part.size;
    const x0 = part.at[0] - grow, y0 = part.at[1] - grow, z0 = part.at[2] - grow;
    const x1 = part.at[0] + w + grow, y1 = part.at[1] + h + grow, z1 = part.at[2] + d + grow;
    const [u, v] = uv;
    // the corner where the picture starts, where its right and its bottom end, its place on the skin, its shade
    const faces: [V, V, V, number, number, number, number, number][] = [
      [[x0, y1, z1], [x1, y1, z1], [x0, y0, z1], u + d, v + d, w, h, 0],
      [[x0, y1, z0], [x0, y1, z1], [x0, y0, z0], u, v + d, d, h, 1],
      [[x1, y1, z1], [x1, y1, z0], [x1, y0, z1], u + d + w, v + d, d, h, 2],
      [[x0, y1, z0], [x1, y1, z0], [x0, y1, z1], u + d, v, w, d, 0],
      [[x0, y0, z1], [x1, y0, z1], [x0, y0, z0], u + d + w, v, w, d, 3],
    ];
    for (const [a, b, c, sx, sy, sw, sh, shade] of faces) {
      const o = place(a, part), r = place(b, part), t = place(c, part);
      const ux = r[0] - o[0], uy = r[1] - o[1], vx = t[0] - o[0], vy = t[1] - o[1];
      if (ux * vy - uy * vx <= 0) continue; // turned away
      const k = devicePixelRatio;
      if (part.mirror) g.setTransform((-ux / sw) * k, (-uy / sw) * k, (vx / sh) * k, (vy / sh) * k, r[0] * k, r[1] * k);
      else g.setTransform((ux / sw) * k, (uy / sw) * k, (vx / sh) * k, (vy / sh) * k, o[0] * k, o[1] * k);
      g.drawImage(shades[shade], sx, sy, sw, sh, -0.03, -0.03, sw + 0.06, sh + 0.06);
    }
  }

  function draw() {
    queued = false;
    if (!canvas || !shades.length) return;
    const k = devicePixelRatio;
    if (canvas.height !== Math.round(H * k)) {
      canvas.width = Math.round(W * k);
      canvas.height = Math.round(H * k);
    }
    const g = canvas.getContext("2d")!;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.clearRect(0, 0, canvas.width, canvas.height);
    g.imageSmoothingEnabled = false;
    for (const p of parts()) {
      box(g, p, p.uv, 0);
      if (p.over) box(g, p, p.over, p.grow ?? 0.25);
    }
  }

  function redraw() {
    if (!queued) {
      queued = true;
      requestAnimationFrame(draw);
    }
  }

  function wear(source: HTMLImageElement | HTMLCanvasElement) {
    old = source.height < 64;
    shades = [0, 0.2, 0.38, 0.55].map((dark) => {
      const c = document.createElement("canvas");
      c.width = 64;
      c.height = 64;
      const g = c.getContext("2d")!;
      g.imageSmoothingEnabled = false;
      g.drawImage(source, 0, 0, 64, old ? 32 : 64);
      g.globalCompositeOperation = "source-atop";
      g.fillStyle = `rgba(12, 8, 34, ${0.1 + dark})`; // the picture's dusk light
      g.fillRect(0, 0, 64, 64);
      return c;
    });
    // slim arms leave the last columns of the wide arm empty
    slim = !old && shades[0].getContext("2d")!.getImageData(54, 24, 1, 1).data[3] === 0;
    redraw();
  }

  $effect(() => {
    const want = seed;
    wear(drawnSkin(want));
    if (!microsoft) return;
    skinOf(want).then((url) => {
      if (!url || want !== seed) return;
      const img = new Image();
      img.onload = () => want === seed && wear(img);
      img.src = url;
    });
  });

  function look(e: PointerEvent) {
    if (!canvas || reduced()) return;
    const r = canvas.getBoundingClientRect();
    const dx = (e.clientX - r.left - r.width / 2) / innerWidth, dy = (e.clientY - r.top - 70) / innerHeight;
    yaw = Math.max(-0.3, Math.min(0.75, dx * 1.1 + 0.35));
    pitch = Math.max(-0.25, Math.min(0.2, dy * 0.4));
    redraw();
  }
</script>

<svelte:window onpointermove={look} onresize={redraw} />
<canvas bind:this={canvas} style:width={`${W}px`} style:height={`${H}px`} aria-hidden="true"></canvas>

<style>
  canvas {
    display: block;
    pointer-events: none;
    filter: drop-shadow(0 14px 22px rgba(4, 2, 14, 0.55));
  }
</style>

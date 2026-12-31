<script lang="ts">
  // The speed curve of a clip: drag points, click beside them to add one.
  import Plus from "@lucide/svelte/icons/plus";
  import Trash from "@lucide/svelte/icons/trash-2";
  let { points, oninput, ondone, kills }: { points: { t: number; v: number }[]; oninput: (p: { t: number; v: number }[]) => void; ondone: () => void; kills: number[] } = $props();
  const W = 260, H = 96, TOP = 4;
  // 0.1x .. 4x on a log scale, 1x in reach
  const y = (v: number) => H - ((Math.log(v) - Math.log(0.1)) / (Math.log(4) - Math.log(0.1))) * H;
  const vOf = (yy: number) => Math.exp(Math.log(0.1) + (1 - yy / H) * (Math.log(4) - Math.log(0.1)));
  let svg: SVGSVGElement;
  let held = $state(-1);
  /** the point clicked last */
  let picked = $state(-1);
  const speedAt = (t: number) => { const k = points.findIndex((x) => x.t >= t); return k <= 0 ? points[Math.max(0, k)].v : points[k - 1].v + ((points[k].v - points[k - 1].v) * (t - points[k - 1].t)) / Math.max(1e-6, points[k].t - points[k - 1].t); };
  /** in the middle of the widest gap */
  function add() {
    let i = 1;
    for (let k = 2; k < points.length; k++) if (points[k].t - points[k - 1].t > points[i].t - points[i - 1].t) i = k;
    const t = (points[i - 1].t + points[i].t) / 2;
    oninput([...points.slice(0, i), { t, v: Math.round(speedAt(t) * 100) / 100 }, ...points.slice(i)]);
    ondone();
    picked = i;
  }
  function remove() {
    oninput(points.filter((_, k) => k !== picked));
    ondone();
    picked = -1;
  }
  const line = $derived.by(() => {
    let s = "";
    for (let i = 0; i <= 80; i++) {
      const p = i / 80, k = points.findIndex((x) => x.t >= p);
      const v = k < 0 ? points[points.length - 1].v : k === 0 ? points[0].v : points[k - 1].v + ((points[k].v - points[k - 1].v) * (p - points[k - 1].t)) / Math.max(1e-6, points[k].t - points[k - 1].t);
      s += `${i ? "L" : "M"}${p * W} ${y(Math.max(0.1, v))}`;
    }
    return s;
  });
  function where(e: PointerEvent) {
    const r = svg.getBoundingClientRect();
    let v = vOf(Math.min(H, Math.max(0, ((e.clientY - r.top) / r.height) * (H + TOP * 2) - TOP)));
    if (Math.abs(v - 1) < 0.07) v = 1;
    return { t: Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), v: Math.min(4, Math.max(0.1, Math.round(v * 100) / 100)) };
  }
  function down(e: PointerEvent) {
    const w = where(e);
    let i = points.findIndex((p) => Math.abs(p.t - w.t) < 0.035);
    if (e.button === 2) {
      if (i > 0 && i < points.length - 1) { oninput(points.filter((_, k) => k !== i)); ondone(); }
      return;
    }
    let list = points;
    if (i < 0) {
      list = [...points, w].sort((a, b) => a.t - b.t);
      i = list.indexOf(w);
      oninput(list);
    }
    held = picked = i;
    svg.setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (held < 0) return;
    const w = where(e), n = points.length;
    const t = held === 0 ? 0 : held === n - 1 ? 1 : Math.min(points[held + 1].t - 0.01, Math.max(points[held - 1].t + 0.01, w.t));
    oninput(points.map((p, k) => (k === held ? { t, v: w.v } : p)));
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<svg bind:this={svg} viewBox={`0 ${-TOP} ${W} ${H + TOP * 2}`} onpointerdown={down} onpointermove={move} onpointerup={() => { if (held >= 0) ondone(); held = -1; }} oncontextmenu={(e) => e.preventDefault()}>
  {#each [0.25, 0.5, 1, 2] as v (v)}<line x1="0" x2={W} y1={y(v)} y2={y(v)} class:one={v === 1} /><text x="3" y={y(v) - 2}>{v}×</text>{/each}
  {#each kills as k, i (i)}<line x1={k * W} x2={k * W} y1="0" y2={H} class="kill" />{/each}
  <path d={line} />
  {#each points as p, i (i)}<circle cx={p.t * W} cy={y(p.v)} r={held === i || picked === i ? 5.5 : 4.5} class:picked={picked === i} />{/each}
  {#if held >= 0 && points[held]}<text class="now" x={Math.min(W - 30, points[held].t * W + 8)} y={Math.max(10, y(points[held].v) - 8)}>{points[held].v.toFixed(2)}×</text>{/if}
</svg>
<div class="under"><button class="btn" onclick={add}><Plus size={12} /> Add point</button><button class="btn" disabled={picked <= 0 || picked >= points.length - 1} title="Click a point on the curve first" onclick={remove}><Trash size={12} /> Remove point</button></div>
<p>Drag a point up for faster, down for slower.</p>

<style>
  svg { display: block; width: 100%; border-radius: 8px; background: var(--bg-sunken); border: 1px solid var(--border); touch-action: none; cursor: crosshair; }
  .under { display: flex; gap: 6px; margin-top: 6px; }
  .under .btn { flex: 1; height: 26px; padding: 0 8px; font-size: 12px; }
  p { margin: 5px 0 6px; font-size: 11.5px; color: var(--text-3); }
  line { stroke: #22202a; stroke-width: 1; }
  line.one { stroke: #3b3848; }
  line.kill { stroke: var(--danger); stroke-dasharray: 2 3; }
  text { font-size: 8px; fill: var(--text-4); }
  text.now { font-size: 11px; fill: #fff; font-weight: 600; }
  path { fill: none; stroke: var(--accent); stroke-width: 2; }
  circle.picked { fill: var(--accent); }
  circle:not(.picked) { fill: #fff; }
  circle { stroke: var(--surface-1); stroke-width: 2; cursor: grab; }
</style>

<script lang="ts">
  // A labelled value: drag the bar, type a number, double-click for the usual value.
  let { label, value, min, max, step = 0.01, def, unit = "", mult = 1, oninput, ondone }: {
    label: string; value: number; min: number; max: number; step?: number; def?: number; unit?: string; mult?: number;
    oninput: (v: number) => void; ondone?: () => void;
  } = $props();
  const digits = $derived(Math.max(0, Math.min(3, Math.ceil(-Math.log10(step * mult) - 1e-9))));
  const share = $derived(Math.max(0, Math.min(1, (value - min) / (max - min))) * 100);
  function type(e: Event & { currentTarget: HTMLInputElement }) {
    const v = parseFloat(e.currentTarget.value.replace(",", ".")) / mult;
    if (Number.isFinite(v)) { oninput(Math.min(max, Math.max(min, v))); ondone?.(); }
    e.currentTarget.value = (value * mult).toFixed(digits) + unit;
  }
</script>

<div class="row" role="group" aria-label={label} ondblclick={(e) => { if (def !== undefined && (e.target as HTMLElement).tagName !== "INPUT" || (e.target as HTMLInputElement).type === "range") { oninput(def ?? value); ondone?.(); } }}>
  <span class="label">{label}</span>
  <input type="range" {min} {max} {step} {value} style:--p={`${share}%`} aria-label={label} oninput={(e) => oninput(+e.currentTarget.value)} onchange={() => ondone?.()} />
  <input class="num" value={(value * mult).toFixed(digits) + unit} aria-label={`${label} number`} onfocus={(e) => e.currentTarget.select()} onchange={type} onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()} />
</div>

<style>
  .row { display: flex; align-items: center; gap: 8px; height: 30px; }
  .label { width: 84px; flex-shrink: 0; font-size: 12px; color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  input[type="range"] { flex: 1; min-width: 0; }
  .num { width: 54px; height: 24px; padding: 0 6px; border: 1px solid transparent; border-radius: 6px; background: var(--surface-2); text-align: right; font-size: 12px; font-variant-numeric: tabular-nums; }
  .num:hover { border-color: var(--border-strong); }
  .num:focus { border-color: var(--accent-line); outline: none; }
</style>

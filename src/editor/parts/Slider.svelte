<script lang="ts">
  // A labelled value: drag the bar, type a number, double-click for the usual value. A diamond adds a keyframe.
  import Diamond from "@lucide/svelte/icons/diamond";
  let { label, value, min, max, step = 0.01, def, unit = "", mult = 1, oninput, ondone, keyed, onkey }: {
    label: string; value: number; min: number; max: number; step?: number; def?: number; unit?: string; mult?: number;
    oninput: (v: number) => void; ondone?: () => void; keyed?: "none" | "some" | "here"; onkey?: () => void;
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
  {#if onkey}
    <button class="key {keyed}" title={keyed === "here" ? "Remove this keyframe" : "Add a keyframe here"} onclick={onkey}><Diamond size={11} fill={keyed === "here" ? "currentColor" : "none"} /></button>
  {/if}
</div>

<style>
  .row { display: flex; align-items: center; gap: 8px; height: 28px; }
  .label { width: 84px; flex-shrink: 0; font-size: 12px; color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  input[type="range"] { flex: 1; min-width: 0; }
  .num { width: 54px; height: 22px; padding: 0 5px; border: 1px solid transparent; border-radius: 4px; background: var(--bg-sunken); text-align: right; font-size: 12px; font-variant-numeric: tabular-nums; }
  .num:hover { border-color: var(--border-strong); }
  .num:focus { border-color: var(--accent-line); outline: none; }
  .key { width: 18px; height: 22px; display: grid; place-items: center; padding: 0; border: 0; background: none; color: var(--text-3); }
  .key:hover { color: var(--text); }
  .key.some { color: #b99b45; }
  .key.here { color: #ffe08a; }
</style>

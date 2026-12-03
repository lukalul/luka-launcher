<script lang="ts" generics="T extends string">
  // A row of mutually exclusive choices. The selected pill slides between options (180 ms).
  let {
    options,
    value,
    onchange,
    disabled = false,
    label,
  }: { options: { value: T; label: string }[]; value: T; onchange: (v: T) => void; disabled?: boolean; label: string } = $props();

  const index = $derived(Math.max(0, options.findIndex((o) => o.value === value)));
</script>

<div class="seg" role="radiogroup" aria-label={label} class:disabled style:--n={options.length}>
  <span class="pill" style:transform={`translateX(${index * 100}%)`}></span>
  {#each options as o (o.value)}
    <button role="radio" aria-checked={o.value === value} class:on={o.value === value} {disabled} onclick={() => o.value !== value && onchange(o.value)}>
      {o.label}
    </button>
  {/each}
</div>

<style>
  .seg {
    position: relative;
    display: grid;
    grid-template-columns: repeat(var(--n), 1fr);
    padding: 3px;
    border-radius: var(--radius);
    background: var(--bg-sunken);
    border: 1px solid var(--border);
  }
  .pill {
    position: absolute;
    top: 3px;
    bottom: 3px;
    left: 3px;
    width: calc((100% - 6px) / var(--n));
    border-radius: 4px;
    background: var(--surface-3);
    border: 1px solid var(--border-strong);
    transition: transform var(--mid) var(--ease);
  }
  button {
    position: relative;
    height: 28px;
    padding: 0 var(--s3);
    border: 0;
    background: transparent;
    color: var(--text-2);
    font-size: 13px;
    font-weight: 500;
    transition: color var(--fast) var(--ease);
  }
  button:hover:not(:disabled) {
    color: var(--text);
  }
  button.on {
    color: var(--text);
  }
  .disabled {
    opacity: 0.6;
  }
</style>

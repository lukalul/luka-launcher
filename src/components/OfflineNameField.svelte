<script lang="ts">
  // Type a name, press Enter: the offline account is added, made active and ready to play. The line under the field
  // says what Minecraft allows while typing; a name already in the list switches to that account instead.
  import { onMount } from "svelte";
  import { app, checkOfflineName } from "../lib/state.svelte";

  let { initial = "", compact = false, autofocus = false, onadded }: { initial?: string; compact?: boolean; autofocus?: boolean; onadded?: () => void } = $props();

  const uid = $props.id();
  let name = $state("");
  let tried = $state(false);
  let saving = $state(false);
  let input: HTMLInputElement | undefined = $state();

  onMount(() => {
    if (initial) {
      name = initial;
      tried = true;
    }
    if (autofocus) input?.focus();
  });

  const check = $derived(checkOfflineName(name, app.accounts, tried));

  async function submit(e: Event) {
    e.preventDefault();
    if (saving) return;
    tried = true;
    if (!check.ok && !check.existing) return;
    saving = true;
    const done = await app.addOffline(name);
    saving = false;
    if (done) {
      name = "";
      tried = false;
      onadded?.();
    }
  }
</script>

<form class="offline" class:compact onsubmit={submit} novalidate>
  <div class="inline">
    <input
      bind:this={input}
      class="field"
      class:invalid={check.tone === "error"}
      bind:value={name}
      oninput={() => (tried = false)}
      placeholder={compact ? "Add offline account" : "Name"}
      spellcheck="false"
      autocomplete="off"
      aria-label="Offline account name"
      aria-invalid={check.tone === "error"}
      aria-describedby={`${uid}-hint`}
    />
    {#if !compact}
      <button class="btn" type="submit" disabled={saving || name.trim() === ""}>{check.existing ? "Switch" : "Add"}</button>
    {/if}
  </div>
  {#if !compact || name !== ""}
    <p id={`${uid}-hint`} class="hint" class:error={check.tone === "error"} aria-live="polite">{check.text}</p>
  {/if}
</form>

<style>
  .offline {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .inline {
    display: flex;
    gap: var(--s2);
  }
  .field.invalid,
  .field.invalid:focus {
    border-color: rgba(240, 106, 106, 0.55);
  }
  .hint {
    min-height: 18px;
    font-size: 12px;
    line-height: 18px;
    color: var(--text-3);
  }
  .hint.error {
    color: var(--danger);
  }
  .compact .hint {
    min-height: 0;
    padding: 0 2px;
  }
</style>

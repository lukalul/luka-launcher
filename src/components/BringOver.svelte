<script lang="ts">
  // Controls, servers, resource packs and (from AxolotlClient) HUD and mod settings from another Minecraft folder on
  // this PC. The other client is only read.
  import { api, message, type OtherClient } from "../lib/api";
  import { app } from "../lib/state.svelte";
  import { notify } from "../lib/notify.svelte";
  import Modal from "./Modal.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let found = $state<OtherClient[] | null>(null);
  let path = $state("");
  let want = $state({ options: true, servers: true, packs: true, mods: true });
  let working = $state(false);
  let error = $state("");
  const from = $derived(found?.find((f) => f.path === path));
  const any = $derived(!!from && ((want.options && from.options > 0) || (want.servers && from.servers > 0) || (want.packs && from.packs > 0) || (want.mods && from.mods > 0)));

  api
    .otherClients()
    .then((f) => {
      found = f;
      path = f[0]?.path ?? "";
    })
    .catch((e) => {
      found = [];
      error = message(e);
    });

  const many = (n: number, one: string, more = one + "s") => `${n} ${n === 1 ? one : more}`;
  function ago(ms: number) {
    const days = Math.floor((Date.now() - ms) / 864e5);
    return days < 1 ? "used today" : days < 2 ? "used yesterday" : days < 60 ? `used ${days} days ago` : `used ${Math.round(days / 30)} months ago`;
  }

  async function bring() {
    if (!from) return;
    working = true;
    error = "";
    try {
      const got = await api.bringOver(from.path, { options: want.options && from.options > 0, servers: want.servers && from.servers > 0, packs: want.packs && from.packs > 0, mods: want.mods && from.mods > 0 });
      const parts = [got.options && "your controls", got.servers && many(got.servers, "server"), got.packs && many(got.packs, "resource pack"), got.mods && `the settings of ${many(got.mods, "mod")}`].filter(Boolean) as string[];
      notify({
        kind: "success",
        title: parts.length ? `Brought over from ${from.name}` : "Nothing new to bring over",
        detail: parts.length ? parts.join(", ").replace(/, ([^,]*)$/, " and $1").replace(/^y/, "Y") + "." : "luka already has all of it.",
      });
      app.serversChanged++;
      onclose();
    } catch (e) {
      error = message(e);
    } finally {
      working = false;
    }
  }
</script>

{#snippet part(key: "options" | "servers" | "packs" | "mods", label: string, note: string, there: boolean)}
  <label class="check" class:none={!there}>
    <input type="checkbox" checked={want[key] && there} disabled={!there || working} onchange={() => (want[key] = !want[key])} />
    <span class="box" aria-hidden="true"></span>
    <span>{label}</span>
    <span class="faint">{note}</span>
  </label>
{/snippet}

<Modal title="Bring your settings over" {onclose} locked={working} width={480}>
  {#if !found}
    <p class="faint">Looking for other clients on this PC</p>
  {:else if !found.length}
    <p>No other Minecraft with settings was found on this PC.</p>
  {:else}
    <div class="list" role="radiogroup" aria-label="Bring over from">
      {#each found as f (f.path)}
        <button class="from" class:on={f.path === path} role="radio" aria-checked={f.path === path} title={f.path} disabled={working} onclick={() => (path = f.path)}>
          <span class="name">{f.name}</span>
          <span class="faint">{ago(f.used)}</span>
        </button>
      {/each}
    </div>
    {#if from}
      <div class="parts">
        {@render part("options", "Controls and options", from.options ? "keys, mouse, field of view, sounds, chat" : "none saved", from.options > 0)}
        {@render part("servers", "Server list", from.servers ? many(from.servers, "server") : "none saved", from.servers > 0)}
        {@render part("packs", "Resource packs", from.packs ? `${from.packs} for 1.7 to 1.12` : "none for these versions", from.packs > 0)}
        {#if from.mods}
          {@render part("mods", "HUD and mod settings", `${many(from.mods, "mod")} luka has too`, true)}
        {/if}
      </div>
    {/if}
    <p class="faint small">{from?.name ?? "The other client"} stays as it is. Servers and packs luka already has are not added twice.{working && want.packs ? " Unpacked resource packs can take a minute." : ""}</p>
  {/if}
  {#if error}<p class="err">{error}</p>{/if}
  {#snippet actions()}
    <button class="btn ghost" onclick={onclose} disabled={working}>{found && !found.length ? "Close" : "Cancel"}</button>
    {#if found?.length}
      <button class="btn primary" onclick={bring} disabled={!any || working}>{working ? "Bringing over" : "Bring over"}</button>
    {/if}
  {/snippet}
</Modal>

<style>
  .list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 188px;
    overflow: auto;
  }
  .from {
    display: flex;
    justify-content: space-between;
    gap: var(--s3);
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-sunken);
    color: var(--text);
    text-align: left;
    transition: border-color var(--fast) var(--ease);
  }
  .from:hover {
    border-color: var(--border-strong);
  }
  .from.on {
    border-color: var(--accent);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }
  .from .faint {
    flex-shrink: 0;
    font-size: 12px;
  }
  .parts {
    display: flex;
    flex-direction: column;
    gap: var(--s1);
    margin: var(--s3) 0;
  }
  .check .faint {
    margin-left: auto;
    font-size: 12px;
  }
  .none {
    opacity: 0.5;
  }
  .small {
    font-size: 12px;
  }
  .err {
    margin-top: var(--s2);
    color: var(--danger);
  }
</style>

<script lang="ts">
  // Who is in a recording: another name, another skin or hidden, for the selected clips.
  import { untrack } from "svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import Search from "@lucide/svelte/icons/search";
  import { withoutSolidHat } from "../../lib/skin";
  import { call, message, pick } from "../lib/bridge";
  import { emptyCast, GROUPS, isChanged, sorted, tidy, withChange, type Player } from "../lib/people";
  import { ed } from "../lib/store.svelte";
  import type { Cast, Change, Clip, Media } from "../lib/types";

  let { clip, media, drafts = $bindable() }: { clip: Clip; media: Media; drafts: Record<string, Cast> } = $props();

  const MOST = 100;
  const same = (a: Cast | undefined, b: Cast | undefined) => JSON.stringify(tidy(a) ?? null) === JSON.stringify(tidy(b) ?? null);
  const cast = $derived(drafts[clip.id] ?? clip.cast ?? emptyCast());
  const waiting = $derived(!same(cast, clip.cast));
  /** other clips of this recording that show other players than this one */
  const others = $derived(ed.project.events.filter((x) => x.media === media.id && !same(x.cast, cast) && !ed.withLinked(ed.selected).includes(x.id)).length);

  let players = $state.raw<Player[] | null>(null);
  let problem = $state("");
  // every edit makes new objects of clip and media; only another recording or clip starts over
  const path = $derived(media.path), id = $derived(clip.id);
  $effect(() => {
    const asked = path;
    players = null;
    problem = "";
    call<Player[]>("players", { path: asked }).then((v) => { if (asked === path) players = v; }, (e) => { if (asked === path) { players = []; problem = message(e); } });
  });

  let query = $state(""), open = $state("");
  $effect(() => { void id; open = ""; });
  // the order stays while a player is edited, so the row does not jump away under the mouse
  const listed = $derived.by(() => { void open; void id; const q = query, p = players ?? []; return untrack(() => sorted(p, cast, q)); });

  const of = (who: string) => cast.people.find((x) => x.who === who);
  const put = (next: Cast, to = id) => (drafts = { ...drafts, [to]: next });
  const set = (who: string, over: Partial<Change>) => put(withChange(cast, who, over));
  const group = (id: string) => put({ ...cast, hide: cast.hide.includes(id) ? cast.hide.filter((x) => x !== id) : [...cast.hide, id] });
  function apply(all = false) {
    ed.setCast(cast, all);
    const { [id]: _, ...rest } = drafts;
    drafts = rest;
  }

  // ---------------------------------------------------------------- skins

  interface Got { skin: string; picture: string; slim?: boolean }
  let heads = $state.raw<Record<string, string | null>>({});
  let wanted = $state(""), busy = $state(false);
  const head = async (skin: string, picture: string | null) => {
    const v = picture && ((await withoutSolidHat(picture)) ?? picture);
    heads = { ...heads, [skin]: v };
  };
  const asked = new Set<string>();
  $effect(() => {
    for (const { skin } of cast.people) {
      if (!skin || asked.has(skin)) continue;
      asked.add(skin);
      void call<string | null>("skin_picture", { skin }).then((v) => head(skin, v), () => {});
    }
  });
  async function skin(who: string, from: string, get: () => Promise<Got>) {
    const to = id;
    busy = true;
    const v = await ed.try(get);
    busy = false;
    if (!v) return;
    asked.add(v.skin);
    void head(v.skin, v.picture);
    // the answer belongs to the clip it was asked for, also when another one is selected by now
    const now = drafts[to] ?? ed.project.events.find((x) => x.id === to)?.cast;
    put(withChange(now, who, { skin: v.skin, from, slim: v.slim }), to);
    wanted = "";
  }
  async function file(who: string) {
    const [path] = await pick("skin");
    if (path) await skin(who, path.replace(/^.*[\\/]/, ""), () => call<Got>("skin_file", { path }));
  }
  function player(who: string) {
    const name = wanted.trim();
    if (name && !busy) void skin(who, name, () => call<Got>("skin_player", { name }));
  }
  /** A row opened at the lower edge of the list moves up until all of it is in view, also when it grows by the arms. */
  function seen(el: HTMLElement, _skin: boolean) {
    const update = () => el.scrollIntoView({ block: "nearest" });
    update();
    return { update };
  }
  const said = (x: Change) => [x.hide && "hidden", x.name && x.name !== x.who && x.name.replace(/&[0-9a-fk-or]/gi, ""), x.skin && "new skin"].filter(Boolean).join(", ");
</script>

{#snippet face(skin: string, size: number)}
  <span class="face" style:width={`${size}px`} style:height={`${size}px`}>
    {#if heads[skin]}
      {#each [8, 40] as x (x)}<i style:background-image={`url(${heads[skin]})`} style:background-size={`${size * 8}px auto`} style:background-position={`${(-size * x) / 8}px ${-size}px`}></i>{/each}
    {/if}
  </span>
{/snippet}

<p class="note">Give players another name or skin, or hide them. This only changes your video. It is encoded again when you apply.</p>
<label class="search"><Search size={13} /><input placeholder="Search players" bind:value={query} /></label>
<div class="list">
  {#if !players}
    <p class="note">Reading the recording…</p>
  {:else}
    {#each listed.slice(0, MOST) as p (p.name)}
      {@const x = of(p.name)}
      <button class="player" class:far={!p.near && !isChanged(x)} class:open={open === p.name} aria-expanded={open === p.name} title={p.near ? "" : "Was on the server, but not close enough to be seen"} onclick={() => { open = open === p.name ? "" : p.name; wanted = ""; }}>
        <ChevronRight size={12} class={open === p.name ? "down" : ""} />
        {#if x?.skin}{@render face(x.skin, 16)}{/if}
        <b>{p.name}</b>
        {#if x && isChanged(x)}<em>{said(x)}</em>{:else if p.name === media.player}<small>recorded this</small>{/if}
        {#if x?.hide}<EyeOff size={12} />{/if}
      </button>
      {#if open === p.name}
        <div class="change" use:seen={!!x?.skin}>
          <label class="row"><span>Name</span><input class="field" maxlength="48" placeholder={p.name} value={x?.name ?? ""} oninput={(e) => set(p.name, { name: e.currentTarget.value })} /></label>
          <p class="note">For colors write &amp;a green, &amp;c red, &amp;b blue or &amp;6 gold before the name.</p>
          <div class="row"><span>Skin</span><span class="skin">{#if x?.skin}{@render face(x.skin, 20)}<b title={x.from}>{x.from ?? "New skin"}</b>{:else}As recorded{/if}</span></div>
          <div class="pair"><button class="btn" title="A PNG picture, 64x64 or 64x32" disabled={busy} onclick={() => file(p.name)}>Choose a picture</button><button class="btn" disabled={!x?.skin} onclick={() => set(p.name, { skin: undefined, from: undefined, slim: undefined })}>As recorded</button></div>
          <div class="pair"><input class="field" maxlength="16" placeholder="Skin of a player" aria-label="Name of the player whose skin to use" bind:value={wanted} onkeydown={(e) => e.key === "Enter" && player(p.name)} /><button class="btn use" disabled={busy || !wanted.trim()} onclick={() => player(p.name)}>{busy ? "Looking…" : "Use"}</button></div>
          {#if x?.skin}
            <label class="row"><span>Arms</span><select value={x.slim === undefined ? "" : String(x.slim)} onchange={(e) => { const v = e.currentTarget.value; set(p.name, { slim: v ? v === "true" : undefined }); }}><option value="">Automatic</option><option value="false">Classic</option><option value="true">Slim</option></select></label>
          {/if}
          <label class="row"><span>Hide this player</span><input type="checkbox" checked={!!x?.hide} onchange={(e) => set(p.name, { hide: e.currentTarget.checked || undefined })} /></label>
        </div>
      {/if}
    {:else}
      <p class="note">{problem || (query ? "Nobody has this name." : "No players in this recording.")}</p>
    {/each}
    {#if listed.length > MOST}<p class="note">{listed.length - MOST} more. Search for a name to find them.</p>{/if}
  {/if}
</div>
<div class="row"><span>Shown</span><div class="chips">{#each GROUPS as [id, name] (id)}<button class:off={cast.hide.includes(id)} title={cast.hide.includes(id) ? "Hidden" : "Shown"} onclick={() => group(id)}>{name}</button>{/each}</div></div>
<div class="pair"><button class="btn primary" disabled={!waiting} onclick={() => apply()}>Apply</button><button class="btn" disabled={!tidy(cast)} onclick={() => put(emptyCast())}>Reset all</button></div>
{#if others}<button class="btn wide" onclick={() => apply(true)}>Use for all clips of this recording</button>{/if}

<style>
  .note { margin: 4px 0 6px; font-size: 11.5px; color: var(--text-3); line-height: 1.45; }
  .search { display: flex; align-items: center; gap: 6px; height: 28px; padding: 0 8px; border: 1px solid var(--border-strong); border-radius: 5px; background: var(--bg-sunken); color: var(--text-3); }
  .search input { flex: 1; min-width: 0; border: 0; background: none; color: var(--text); font-size: 12px; outline: none; }
  .list { max-height: 330px; margin: 6px -6px; overflow: hidden auto; }
  .list > .note { padding: 0 6px; }
  .player { display: flex; align-items: center; gap: 6px; width: 100%; height: 26px; padding: 0 6px; border: 0; border-radius: 5px; background: none; color: var(--text-2); font-size: 12px; text-align: left; }
  .player:hover, .player.open { background: var(--surface-2); color: var(--text); }
  .player.open { border-radius: 5px 5px 0 0; }
  .player.far { color: var(--text-3); }
  .player b { font-weight: 500; }
  .player em { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-style: normal; font-size: 11.5px; color: var(--lavender); text-align: right; }
  .player small { flex: 1; font-size: 11px; color: var(--text-3); text-align: right; }
  .player :global(svg) { flex-shrink: 0; color: var(--text-3); transition: transform var(--fast) var(--ease); }
  .player :global(.down) { transform: rotate(90deg); }
  .change { margin-bottom: 4px; padding: 2px 8px 6px; border-radius: 0 0 5px 5px; background: var(--surface-2); }
  .face { position: relative; flex-shrink: 0; overflow: hidden; border-radius: 3px; background: var(--surface-3); }
  .face i { position: absolute; inset: 0; image-rendering: pixelated; }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 30px; font-size: 12px; color: var(--text-2); }
  .field { height: 28px; min-width: 0; padding: 0 8px; border-radius: 5px; font-size: 12px; }
  .row .field { max-width: 170px; }
  .skin { display: flex; align-items: center; gap: 6px; min-width: 0; max-width: 170px; }
  .skin b { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 500; color: var(--text); }
  select { height: 28px; min-width: 0; flex: 1; max-width: 170px; padding: 0 6px; border: 1px solid var(--border-strong); border-radius: 5px; background: var(--bg-sunken); color: var(--text); font: inherit; font-size: 12px; outline: none; }
  select:focus-visible { border-color: var(--accent-line); }
  .pair { display: flex; gap: 6px; margin: 6px 0; }
  .pair .btn { flex: 1; min-width: 0; padding: 0 8px; }
  .change .btn { height: 28px; font-size: 12px; }
  .pair .btn.use { flex: 0 0 72px; }
  .wide { width: 100%; }
  .chips { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 5px; margin: 6px 0; }
  .chips button { height: 26px; padding: 0 9px; border: 1px solid var(--border-strong); border-radius: 5px; background: var(--surface-2); color: var(--text-2); font-size: 12px; }
  .chips button:hover { color: var(--text); background: var(--surface-3); }
  .chips button.off { color: var(--text-3); text-decoration: line-through; background: transparent; }
</style>

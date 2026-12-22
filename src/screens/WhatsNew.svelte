<script lang="ts">
  // Release notes from the signed update list, newest first. Notes with a picture come as cards, the rest as a list.
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import { fade } from "svelte/transition";
  import { app } from "../lib/state.svelte";
  import { groups } from "../lib/news";
  import NewsPicture from "../components/NewsPicture.svelte";

  let large = $state<{ src: string; alt: string } | null>(null);
  let closer = $state<HTMLButtonElement | null>(null);
  $effect(() => closer?.focus());
</script>

<section class="page">
  <header>
    <div>
      <h1>What's new</h1>
      <p class="muted">
        {#if app.manifestState === "loading"}Checking for updates{:else if app.manifestState === "offline"}Saved notes; luka's server could not be reached{:else if app.manifestState === "error"}{app.manifestError}{:else}Straight from luka's update list{/if}
      </p>
    </div>
    <button class="btn ghost" onclick={() => app.refreshManifest(true)} disabled={app.manifestState === "loading"}>
      <span class="spin" class:on={app.manifestState === "loading"}><RefreshCw size={14} strokeWidth={1.75} /></span>
      Refresh
    </button>
  </header>

  <div class="list">
    {#if !app.manifest || app.manifest.changelog.length === 0}
      <p class="faint">No release notes yet.</p>
    {:else}
      {#each app.manifest.changelog as release, i (release.version)}
        <article class:first={i === 0}>
          <div class="head">
            <h2>luka {release.version}</h2>
            {#if i === 0}<span class="tag">Latest</span>{/if}
          </div>
          {#each groups(release) as group, g (g)}
            {#if group.title && (group.plain.length || g > 0)}<h3>{group.title}</h3>{/if}
            {#if group.shown.length}
              <div class="shown">
                {#each group.shown as note (note.index)}
                  <div class="item">
                    <NewsPicture version={release.version} note={note.index} alt={note.alt ?? ""} open={(src) => (large = { src, alt: note.alt ?? "" })} />
                    <div>
                      {#if note.title}<h4>{note.title}</h4>{/if}
                      <p>{note.text}</p>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
            {#if group.plain.length}
              <ul>
                {#each group.plain as note (note.index)}
                  <li>{note.text}</li>
                {/each}
              </ul>
            {/if}
          {/each}
        </article>
      {/each}
    {/if}
  </div>
</section>

<svelte:window onkeydown={(e) => e.key === "Escape" && (large = null)} />
{#if large}
  <button class="large" bind:this={closer} onclick={() => (large = null)} aria-label="Close the picture" transition:fade={{ duration: 120 }}>
    <img src={large.src} alt={large.alt} />
  </button>
{/if}

<style>
  .page {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--s3);
    padding: 0 28px 20px 36px;
  }
  header p {
    margin-top: var(--s1);
  }
  .spin {
    display: inline-flex;
  }
  .spin.on {
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .list {
    flex: 1;
    overflow: auto;
    padding: 0 22px var(--s5) 36px;
  }
  article {
    max-width: 860px;
    padding: var(--s3) 0 var(--s4);
    border-bottom: 1px solid rgba(255, 255, 255, 0.08);
  }
  article:last-child {
    border-bottom: 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--s2);
  }
  h2 {
    font-size: 20px;
    font-weight: 600;
  }
  h3 {
    margin-top: var(--s4);
    font-size: 15px;
    font-weight: 600;
  }
  .shown {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--s4) var(--s3);
    margin-top: var(--s3);
  }
  /* the first one is the headline: larger, its text beside it */
  .first .item:first-child:nth-last-child(odd) {
    grid-column: 1 / -1;
    display: grid;
    grid-template-columns: 3fr 2fr;
    gap: var(--s4);
    align-items: center;
  }
  .first .item:first-child:nth-last-child(odd) h4 {
    margin: 0;
    font-size: 20px;
  }
  h4 {
    margin: 10px 0 0;
    font-size: 15px;
    font-weight: 600;
  }
  .item p {
    margin-top: var(--s1);
    color: var(--text-2);
    line-height: 1.5;
    user-select: text;
  }
  .large {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: grid;
    place-items: center;
    padding: var(--s4);
    border: 0;
    background: rgba(5, 4, 10, 0.88);
    cursor: zoom-out;
  }
  .large img {
    max-width: 100%;
    max-height: calc(100vh - 2 * var(--s4));
    border-radius: var(--radius);
  }
  .tag {
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 999px;
    color: var(--lavender);
    background: var(--accent-soft);
  }
  ul {
    max-width: 640px;
    margin: var(--s2) 0 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }
  li {
    position: relative;
    padding-left: var(--s3);
    color: var(--text-2);
    user-select: text;
  }
  li::before {
    content: "";
    position: absolute;
    left: 2px;
    top: 9px;
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: var(--text-3);
  }
</style>

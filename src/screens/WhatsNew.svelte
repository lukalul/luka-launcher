<script lang="ts">
  // Release notes from the signed update list, newest first.
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import { app } from "../lib/state.svelte";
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
          <ul>
            {#each release.notes as note, n (n)}
              <li>{note}</li>
            {/each}
          </ul>
        </article>
      {/each}
    {/if}
  </div>
</section>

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
    padding: var(--s4) var(--s5) var(--s3);
    border-bottom: 1px solid var(--border);
  }
  h1 {
    font-size: 20px;
    font-weight: 600;
    letter-spacing: -0.01em;
    line-height: 1.3;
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
    padding: var(--s3) var(--s5) var(--s5);
  }
  article {
    max-width: 640px;
    padding: var(--s3) 0 var(--s4);
    border-bottom: 1px solid var(--border);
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
    font-size: 15px;
    font-weight: 600;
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
  .first li {
    color: var(--text);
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

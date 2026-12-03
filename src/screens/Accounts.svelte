<script lang="ts">
  // Accounts shared with the game and the previous launcher (accounts.properties). One click on a card makes it the
  // active account; removing one offers Undo in a notification; a typed name plus Enter adds an offline account.
  import Trash from "@lucide/svelte/icons/trash-2";
  import Check from "@lucide/svelte/icons/check";
  import LogIn from "@lucide/svelte/icons/log-in";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import { flip } from "svelte/animate";
  import { fly } from "svelte/transition";
  import type { Account } from "../lib/api";
  import { app } from "../lib/state.svelte";
  import { reduced, rise } from "../lib/motion";
  import Avatar from "../components/Avatar.svelte";
  import OfflineNameField from "../components/OfflineNameField.svelte";

  function onkey(e: KeyboardEvent, a: Account) {
    if (e.target !== e.currentTarget) return;
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      app.selectAccount(a);
    } else if (e.key === "Delete") {
      e.preventDefault();
      app.removeAccount(a);
    }
  }
</script>

<section class="page">
  <header>
    <h1>Accounts</h1>
    <p class="muted">The game plays as the active account. The list is shared with the game's own account screen.</p>
  </header>

  <div class="scroll">
    <div class="list" role="radiogroup" aria-label="Accounts">
      {#each app.accounts as a (a.kind + a.uuid)}
        <div
          class="acct"
          class:active={a.selected}
          role="radio"
          aria-checked={a.selected}
          tabindex="0"
          aria-disabled={app.busy}
          onclick={() => !app.busy && app.selectAccount(a)}
          onkeydown={(e) => !app.busy && onkey(e, a)}
          animate:flip={{ duration: reduced() ? 0 : 180 }}
          in:fly={rise(180)}
        >
          <Avatar seed={a.uuid} size={32} microsoft={a.kind === "msa"} />
          <span class="name">{a.name}</span>
          <span class="tag">{a.kind === "msa" ? "Microsoft" : "Offline"}</span>
          <span class="state">
            {#if a.selected}
              <Check size={14} strokeWidth={2.25} /> Active
            {:else}
              <span class="use">Use</span>
            {/if}
          </span>
          <button
            class="btn icon ghost remove"
            aria-label={`Remove ${a.name}`}
            title="Remove"
            disabled={app.busy}
            onclick={(e) => {
              e.stopPropagation();
              app.removeAccount(a);
            }}
          >
            <Trash size={15} strokeWidth={1.75} />
          </button>
        </div>
      {:else}
        <p class="empty">No accounts yet. Type a name below or sign in with Microsoft.</p>
      {/each}
    </div>

    <h2 class="caption add-title">Add an account</h2>
    <div class="add">
      <div class="card option">
        <div class="opt-head"><UserPlus size={16} strokeWidth={1.75} /><span>Offline account</span></div>
        <p class="desc">For singleplayer and servers in offline mode. Ready as soon as you press Enter.</p>
        {#key app.demoOfflineText}
          <OfflineNameField initial={app.demoOfflineText ?? ""} />
        {/key}
      </div>
      <div class="card option">
        <div class="opt-head"><LogIn size={16} strokeWidth={1.75} /><span>Microsoft account</span></div>
        <p class="desc">For servers in online mode, with your own skin. You enter a short code on microsoft.com.</p>
        <div class="ms">
          <button class="btn primary" disabled={app.busy} onclick={() => app.signInMicrosoft()}>Sign in with Microsoft</button>
        </div>
        <p class="foot">luka never sees your password.</p>
      </div>
    </div>
  </div>
</section>

<style>
  .page {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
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
  .scroll {
    flex: 1;
    overflow: auto;
    padding: var(--s4) var(--s5) var(--s5);
  }
  .list {
    max-width: 680px;
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }
  .acct {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 56px;
    padding: 0 var(--s2) 0 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface-1);
    cursor: pointer;
    transition:
      background var(--fast) var(--ease),
      border-color var(--fast) var(--ease);
  }
  .acct:hover {
    background: var(--surface-2);
    border-color: var(--border-strong);
  }
  .acct.active {
    background: var(--surface-2);
    border-color: var(--accent-line);
    cursor: default;
  }
  .acct[aria-disabled="true"] {
    cursor: default;
  }
  .name {
    font-weight: 600;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tag {
    flex-shrink: 0;
    height: 20px;
    padding: 0 var(--s2);
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    line-height: 20px;
    color: var(--text-2);
    background: var(--surface-3);
  }
  .state {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding-right: var(--s1);
    font-size: 12px;
    font-weight: 600;
    color: var(--lavender);
  }
  .use {
    font-weight: 500;
    color: var(--text-3);
    opacity: 0;
    transition: opacity var(--fast) var(--ease);
  }
  .acct:hover .use,
  .acct:focus-visible .use {
    opacity: 1;
  }
  .remove {
    color: var(--text-3);
  }
  .remove:hover:not(:disabled) {
    color: var(--danger);
    background: var(--danger-soft);
  }
  .empty {
    padding: var(--s3) 0;
    color: var(--text-3);
  }
  .add-title {
    margin: var(--s5) 0 var(--s2);
  }
  .add {
    max-width: 680px;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--s3);
  }
  .option {
    display: flex;
    flex-direction: column;
    padding: 20px;
  }
  .opt-head {
    display: flex;
    align-items: center;
    gap: var(--s2);
    font-weight: 600;
  }
  .opt-head :global(svg) {
    color: var(--lavender);
  }
  .desc {
    margin: var(--s1) 0 var(--s3);
    font-size: 12px;
    color: var(--text-3);
  }
  .ms {
    display: flex;
  }
  .foot {
    margin-top: 6px;
    font-size: 12px;
    line-height: 18px;
    color: var(--text-3);
  }
</style>

<script lang="ts">
  // The launcher's and the game's output (secrets already removed on the Rust side). Follows the end unless the
  // player scrolled up to read.
  import { app } from "../lib/state.svelte";

  let box: HTMLDivElement | undefined = $state();
  let follow = true;

  $effect(() => {
    void app.log.length;
    if (box && follow) queueMicrotask(() => box && (box.scrollTop = box.scrollHeight));
  });

  function onscroll() {
    if (!box) return;
    follow = box.scrollHeight - box.scrollTop - box.clientHeight < 24;
  }
</script>

<div class="log" bind:this={box} {onscroll}>
  {#if app.log.length === 0}
    <p class="empty">Nothing yet. The game's output shows here while it starts and runs.</p>
  {:else}
    {#each app.log as line, i (i)}
      <div class="line" class:err={/ERROR|Exception|FATAL/.test(line)} class:warn={/WARN/.test(line)}>{line}</div>
    {/each}
  {/if}
</div>

<style>
  .log {
    height: 100%;
    overflow: auto;
    padding: 12px var(--s3);
    background: var(--bg-sunken);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    font-family: var(--mono);
    font-size: 11.5px;
    line-height: 1.6;
    color: var(--text-2);
    user-select: text;
  }
  .line {
    white-space: pre-wrap;
    word-break: break-word;
  }
  .line.warn {
    color: #d9b277;
  }
  .line.err {
    color: #ef8f8f;
  }
  .empty {
    font-family: var(--font);
    color: var(--text-3);
  }
</style>

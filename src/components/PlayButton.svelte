<script lang="ts">
  // The one big element. Idle: a white "Play". Getting ready: the button fills with progress and shows how far.
  // Running: "Playing" with a slow breathing dot (the only looping motion besides progress).
  import Play from "@lucide/svelte/icons/play";
  import { app } from "../lib/state.svelte";

  const phase = $derived(app.progress.phase);
  const pct = $derived(Math.round(Math.min(1, Math.max(0, app.progress.fraction)) * 100));
</script>

<button class="play" class:preparing={phase === "preparing"} class:running={phase === "running"} disabled={phase !== "idle"} onclick={() => app.play()}>
  <span class="fill" style:transform={`scaleX(${phase === "preparing" ? Math.max(0.02, app.progress.fraction) : 0})`}></span>
  <span class="content">
    {#if phase === "idle"}
      <Play size={18} strokeWidth={2} fill="currentColor" />
      <span>Play</span>
    {:else if phase === "preparing"}
      <span class="spinner" aria-hidden="true"></span>
      <span>{app.task === "repair" ? "Repairing" : "Getting ready"}</span>
      <span class="pct">{pct}%</span>
    {:else}
      <span class="breath" aria-hidden="true"></span>
      <span>Playing</span>
    {/if}
  </span>
</button>

<style>
  .play {
    position: relative;
    overflow: hidden;
    width: 204px;
    height: 52px;
    border: 0;
    border-radius: 12px;
    background: #fff;
    color: #14101f;
    font-size: 17px;
    font-weight: 700;
    flex-shrink: 0;
    transition:
      background var(--mid) var(--ease),
      transform var(--fast) var(--ease),
      box-shadow var(--mid) var(--ease);
  }
  .play:hover:not(:disabled) {
    background: #e6e0f5;
  }
  .play:active:not(:disabled) {
    background: #d3cae8;
    transform: scale(0.985);
  }
  .play.preparing {
    color: #fff;
    font-size: 15px;
    background: #3a2f63;
  }
  .play.running {
    background: rgba(255, 255, 255, 0.08);
    font-size: 15px;
    color: var(--text);
    box-shadow: inset 0 0 0 1px var(--border-strong);
  }
  .fill {
    position: absolute;
    inset: 0;
    background: var(--accent);
    transform-origin: left;
    transition: transform var(--slow) var(--ease);
  }
  .content {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    width: 100%;
  }
  .pct {
    font-variant-numeric: tabular-nums;
    font-weight: 500;
    opacity: 0.8;
  }
  .spinner {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 2px solid rgba(255, 255, 255, 0.3);
    border-top-color: #fff;
    animation: spin 0.8s linear infinite;
  }
  .breath {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--ok);
    animation: breathe 2.4s ease-in-out infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @keyframes breathe {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.35;
    }
  }
</style>

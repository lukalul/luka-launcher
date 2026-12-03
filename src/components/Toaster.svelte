<script lang="ts">
  // The notification stack in the bottom-right corner (newest nearest the corner). Hovering it pauses the timers.
  import { flip } from "svelte/animate";
  import { fly, fade } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { notifier } from "../lib/notify.svelte";
  import { reduced } from "../lib/motion";
  import Toast from "./Toast.svelte";

  const d = (ms: number) => (reduced() ? 0 : ms);
</script>

<section class="stack" aria-label="Notifications" onmouseenter={() => notifier.pause()} onmouseleave={() => notifier.resume()}>
  {#each notifier.items as n (n.id)}
    <div class="slot" animate:flip={{ duration: d(180), easing: cubicOut }} in:fly={{ y: 8, duration: d(180), easing: cubicOut }} out:fade={{ duration: d(120) }}>
      <Toast notice={n} />
    </div>
  {/each}
</section>

<style>
  .stack {
    position: fixed;
    right: var(--s3);
    bottom: var(--s3);
    z-index: 60;
    width: 360px;
    display: flex;
    flex-direction: column;
    gap: var(--s2);
    pointer-events: none;
  }
  .slot {
    pointer-events: auto;
  }
</style>

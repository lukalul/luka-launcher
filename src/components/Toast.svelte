<script lang="ts">
  // One notification: a small icon for its kind, the title, an optional detail (two lines, "Show more" when it is
  // longer), an optional action, and a close button.
  import Info from "@lucide/svelte/icons/info";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import X from "@lucide/svelte/icons/x";
  import { notifier, type Notice } from "../lib/notify.svelte";

  let { notice }: { notice: Notice } = $props();

  const icons = { info: Info, success: CircleCheck, warning: TriangleAlert, error: CircleAlert };
  const Icon = $derived(icons[notice.kind]);

  let detailEl: HTMLParagraphElement | undefined = $state();
  let long = $state(false);
  let open = $state(false);

  $effect(() => {
    void notice.detail;
    if (detailEl && !open) long = detailEl.scrollHeight > detailEl.clientHeight + 1;
  });
</script>

<div class="toast {notice.kind}" role={notice.kind === "error" ? "alert" : "status"}>
  <span class="icon"><Icon size={16} strokeWidth={2} /></span>
  <div class="text">
    <p class="title">{notice.title}</p>
    {#if notice.detail}
      <p class="detail" class:open bind:this={detailEl}>{notice.detail}</p>
    {/if}
    {#if (long && !open) || notice.action}
      <div class="actions">
        {#if notice.action}
          <button class="act" onclick={() => notifier.act(notice)}>{notice.action.label}</button>
        {/if}
        {#if long && !open}
          <button class="act quiet" onclick={() => (open = true)}>Show more</button>
        {/if}
      </div>
    {/if}
  </div>
  <button class="close" aria-label="Dismiss" title="Dismiss" onclick={() => notifier.dismiss(notice.id)}>
    <X size={14} strokeWidth={1.75} />
  </button>
</div>

<style>
  .toast {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 12px 8px 12px 14px;
    border-radius: var(--radius-lg);
    background: var(--surface-3);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 1px 2px rgba(0, 0, 0, 0.3),
      0 12px 32px rgba(0, 0, 0, 0.42);
  }
  .icon {
    flex-shrink: 0;
    display: grid;
    place-items: center;
    height: 20px;
    color: var(--text-2);
  }
  .success .icon {
    color: var(--ok);
  }
  .warning .icon {
    color: var(--warn);
  }
  .error .icon {
    color: var(--danger);
  }
  .text {
    flex: 1;
    min-width: 0;
    padding-top: 1px;
  }
  .title {
    font-weight: 500;
    line-height: 18px;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .detail {
    margin-top: 2px;
    font-size: 12px;
    line-height: 18px;
    color: var(--text-2);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .detail.open {
    display: block;
    max-height: 180px;
    overflow: auto;
  }
  .actions {
    display: flex;
    gap: var(--s3);
    margin-top: var(--s2);
  }
  .act {
    padding: 0;
    border: 0;
    background: none;
    font-size: 12px;
    font-weight: 600;
    line-height: 18px;
    color: var(--lavender);
    transition: color var(--fast) var(--ease);
  }
  .act:hover {
    color: #ddc8ff;
  }
  .act.quiet {
    font-weight: 500;
    color: var(--text-3);
  }
  .act.quiet:hover {
    color: var(--text-2);
  }
  .close {
    flex-shrink: 0;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    margin-top: -2px;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--text-3);
    transition:
      background var(--fast) var(--ease),
      color var(--fast) var(--ease);
  }
  .close:hover {
    background: var(--surface-2);
    color: var(--text);
  }
</style>

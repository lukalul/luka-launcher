<script lang="ts">
  // Play: who plays, which Minecraft and renderer, the Play button with its progress, the newest release note, and
  // the game log on demand.
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import SquareTerminal from "@lucide/svelte/icons/square-terminal";
  import Send from "@lucide/svelte/icons/send";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import { fly } from "svelte/transition";
  import { api, message, type Problem } from "../lib/api";
  import { app } from "../lib/state.svelte";
  import { notify } from "../lib/notify.svelte";
  import { rise } from "../lib/motion";
  import PlayButton from "../components/PlayButton.svelte";
  import Segmented from "../components/Segmented.svelte";
  import LogPanel from "../components/LogPanel.svelte";
  import logo from "../assets/logo.png";

  const versions = $derived((app.manifest?.versions ?? ["1.8.9"]).map((v) => ({ value: v, label: v })));
  // idek: luka's own client (early access only), Vulkan only, no renderer choice
  const idek = $derived(app.settings?.version === "idek");
  const renderer = $derived(app.settings?.renderer ?? "normal");
  const latest = $derived(app.manifest?.changelog[0]);

  const rendererHint = $derived(
    renderer === "vulkan"
      ? app.settings?.version === "1.21.11"
        ? "luka's VulkanMod (LGPL). Faster on most cards; Normal is the fallback."
        : "luka's Vulkan renderer (Astatine, AGPL). Faster on most cards."
      : "OpenGL. Works on every PC.",
  );

  async function chooseVersion(id: string) {
    try {
      app.settings = await api.chooseVersion(id);
    } catch (e) {
      notify({ kind: "error", title: `Could not switch to Minecraft ${id}`, detail: message(e) });
    }
  }

  async function chooseRenderer(value: string) {
    try {
      app.settings = await api.chooseRenderer(value);
    } catch (e) {
      if (e && typeof e === "object" && "help" in e) app.problem(e as Problem, "luka stays on the Normal renderer.", "warning");
      else notify({ kind: "error", title: "Could not change the renderer", detail: message(e) });
    }
  }

  const subtitle = $derived.by(() => {
    if (app.progress.phase === "preparing") return app.progress.status || (app.task === "repair" ? "Repairing game files" : "Getting ready");
    if (app.progress.phase === "running") return "The game is running. Close it to come back here.";
    if (app.manifestState === "error") return "luka's server could not be reached. Check your connection, then press Play.";
    return "Everything is up to date when you press Play.";
  });
</script>

<section class="home">
  <div class="hero card">
    <div class="copy">
      <span class="caption">{idek ? "idek (test) · Vulkan" : `Minecraft ${app.settings?.version ?? "1.8.9"} · ${renderer === "vulkan" ? "Vulkan" : "Normal"} renderer`}</span>
      <h1>
        {app.progress.phase === "running"
          ? "Have a good game"
          : app.progress.phase === "preparing"
            ? "Getting the game ready"
            : app.selected
              ? `Ready, ${app.selected.name}`
              : "Ready to play"}
      </h1>
      <p class="sub" class:error={app.manifestState === "error" && app.progress.phase === "idle"}>{subtitle}</p>
      <div class="actions">
        <PlayButton />
        <button class="btn ghost" class:on={app.showLog} onclick={() => (app.showLog = !app.showLog)} aria-pressed={app.showLog}>
          <SquareTerminal size={16} strokeWidth={1.75} />
          {app.showLog ? "Hide log" : "Show log"}
        </button>
        {#if app.showLog && app.lastCrash && app.progress.phase === "idle"}
          <button class="btn ghost" onclick={() => (app.dialog = { kind: "logs", crash: true })}>
            <Send size={16} strokeWidth={1.75} />
            Send logs
          </button>
        {/if}
      </div>
    </div>
    <div class="mark" aria-hidden="true">
      <img src={logo} alt="" width="112" height="112" draggable="false" />
    </div>
  </div>

  {#if app.showLog}
    <div class="lower log" in:fly={rise()}>
      <LogPanel />
    </div>
  {:else}
    <div class="lower grid" in:fly={rise()}>
      <div class="card panel">
        <div class="row">
          <span class="caption">Version</span>
          <Segmented label="Minecraft version" options={versions} value={app.settings?.version ?? "1.8.9"} disabled={app.busy} onchange={chooseVersion} />
        </div>
        {#if idek}
        <div class="row">
          <span class="caption">Renderer</span>
          <p class="hint">idek is luka's own 1.8.9 client, for testers. It draws with Vulkan only and keeps its settings in its own folder.</p>
        </div>
        {:else}
        <div class="row">
          <span class="caption">Renderer</span>
          <Segmented
            label="Renderer"
            options={[
              { value: "normal", label: "Normal" },
              { value: "vulkan", label: "Vulkan" },
            ]}
            value={renderer}
            disabled={app.busy}
            onchange={chooseRenderer}
          />
          <p class="hint">{rendererHint}</p>
        </div>
        {/if}
        <button class="link folder" onclick={() => api.openFolder("game").catch((e) => notify({ kind: "error", title: "Could not open the game folder", detail: message(e) }))}>
          <FolderOpen size={14} strokeWidth={1.75} /> Open game folder
        </button>
      </div>

      <div class="card panel news">
        <div class="news-head">
          <span class="caption">What's new</span>
          {#if latest}<span class="tag">luka {latest.version}</span>{/if}
        </div>
        {#if latest}
          <p class="note">{latest.notes[0]}</p>
          {#if latest.notes.length > 1}
            <p class="more faint">and {latest.notes.length - 1} more change{latest.notes.length > 2 ? "s" : ""}</p>
          {/if}
        {:else}
          <p class="note faint">Release notes appear here once the update list has loaded.</p>
        {/if}
        <button class="link" onclick={() => app.go("news")}>All release notes <ArrowRight size={14} strokeWidth={1.75} /></button>
      </div>
    </div>
  {/if}
</section>

<style>
  .home {
    height: 100%;
    display: flex;
    flex-direction: column;
    gap: var(--s3);
    padding: var(--s4) var(--s5) var(--s4);
  }
  .hero {
    position: relative;
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s4);
    padding: var(--s5);
    flex-shrink: 0;
  }
  /* the one glow in the app: faint, behind the mark */
  .hero::after {
    content: "";
    position: absolute;
    right: -60px;
    top: 50%;
    width: 320px;
    height: 320px;
    transform: translateY(-50%);
    background: radial-gradient(closest-side, rgba(158, 89, 255, 0.16), transparent);
    pointer-events: none;
  }
  .copy {
    position: relative;
    z-index: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  h1 {
    margin-top: var(--s2);
    font-size: 28px;
    font-weight: 600;
    line-height: 1.2;
    letter-spacing: -0.015em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    margin-top: var(--s2);
    min-height: 20px;
    color: var(--text-2);
    max-width: 460px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub.error {
    color: var(--warn);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--s2);
    margin-top: var(--s4);
  }
  .actions .btn {
    height: 48px;
    padding: 0 var(--s3);
  }
  .actions .btn.on {
    color: var(--text);
    background: var(--surface-2);
  }
  .mark {
    position: relative;
    z-index: 1;
    flex-shrink: 0;
    margin-right: var(--s3);
  }
  .mark img {
    display: block;
    opacity: 0.95;
  }
  .lower {
    flex: 1;
    min-height: 0;
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--s3);
  }
  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--s3);
    padding: var(--s4);
    min-height: 0;
  }
  .row {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }
  .hint {
    font-size: 12px;
    color: var(--text-3);
  }
  .folder {
    margin-top: auto;
    align-self: flex-start;
  }
  .news-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .tag {
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 999px;
    color: var(--lavender);
    background: var(--accent-soft);
  }
  .note {
    color: var(--text);
    display: -webkit-box;
    -webkit-line-clamp: 5;
    line-clamp: 5;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .more {
    margin-top: calc(var(--s2) * -1);
    font-size: 12px;
  }
  .news .link {
    margin-top: auto;
    align-self: flex-start;
  }
</style>

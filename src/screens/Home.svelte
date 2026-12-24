<script lang="ts">
  // Play: the account's character in a picture from the game, the player's servers, and one bar with version, renderer
  // and the Play button. The game log opens in the middle on demand.
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import SquareTerminal from "@lucide/svelte/icons/square-terminal";
  import Import from "@lucide/svelte/icons/import";
  import Send from "@lucide/svelte/icons/send";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import { fly } from "svelte/transition";
  import { api, message, type Problem, type SavedServer } from "../lib/api";
  import { app } from "../lib/state.svelte";
  import { notify } from "../lib/notify.svelte";
  import { rise } from "../lib/motion";
  import PlayButton from "../components/PlayButton.svelte";
  import Picker from "../components/Picker.svelte";
  import LogPanel from "../components/LogPanel.svelte";
  import Player from "../components/Player.svelte";

  const NOTES: Record<string, string> = {
    "1.8.9": "Hypixel, Bed Wars, most PvP servers",
    "1.7.10": "HCF, KitMap, old combat",
    "1.21.11": "Modern PvP",
    idek: "luka's own client, for testers",
  };
  const versions = $derived((app.manifest?.versions ?? ["1.8.9"]).map((v) => ({ value: v, label: v, hint: NOTES[v] })));
  // idek: luka's own client (early access only), Vulkan only, no renderer choice
  const idek = $derived(app.settings?.version === "idek");
  const renderer = $derived(app.settings?.renderer ?? "normal");
  const latest = $derived(app.manifest?.changelog[0]);
  const renderers = $derived([
    {
      value: "vulkan",
      label: "Vulkan",
      hint: app.settings?.version === "1.21.11" ? "luka's VulkanMod. Faster on most cards." : "luka's own renderer. Faster on most cards, and runs shader packs.",
    },
    { value: "normal", label: "Normal", hint: "OpenGL. Works on every PC." },
  ]);

  // test versions, only for accounts that were given one
  const branches = $derived(app.settings?.branches ?? []);
  const branchChoices = $derived([
    { value: "", label: "Normal", hint: "The luka everyone has" },
    ...branches.map((b) => ({ value: b.id, label: b.name, hint: [b.note, b.version].filter(Boolean).join(" · ") })),
  ]);

  let servers = $state<SavedServer[] | null>(null);
  $effect(() => {
    void app.settings?.version;
    void app.progress.phase; // the list may have changed in the game
    void app.serversChanged;
    api.savedServers().then((s) => (servers = s)).catch(() => (servers = []));
  });
  const shown = $derived((servers ?? []).slice(0, 4));

  async function chooseVersion(id: string) {
    try {
      app.settings = await api.chooseVersion(id);
    } catch (e) {
      notify({ kind: "error", title: `Could not switch to Minecraft ${id}`, detail: message(e) });
    }
  }

  async function chooseBranch(id: string) {
    try {
      app.settings = await api.setSetting("branch", id);
    } catch (e) {
      notify({ kind: "error", title: "Could not change the branch", detail: message(e) });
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

  const status = $derived.by(() => {
    if (app.progress.phase === "preparing") return app.progress.status || (app.task === "repair" ? "Repairing game files" : "Getting ready");
    if (app.progress.phase === "running") return "Close the game to come back here";
    if (app.manifestState === "error") return "luka's server could not be reached";
    return "";
  });
  const title = $derived(app.progress.phase === "running" ? "Have a good game" : app.progress.phase === "preparing" ? "Almost there" : app.selected ? app.selected.name : "Welcome to luka");
</script>

<section class="home">
  {#if app.selected && !app.showLog}
    <div class="figure"><Player seed={app.selected.uuid} microsoft={app.selected.kind === "msa"} /></div>
  {/if}

  <div class="copy">
    <p class="hello">{app.progress.phase === "idle" && app.selected ? "Ready when you are" : "luka client"}</p>
    <h1>{title}</h1>
    {#if latest && !app.showLog}
      <button class="news" onclick={() => app.go("news")}>
        <span class="tag">New in {latest.version}</span>
        <span class="note">{latest.notes[0]}</span>
        <ArrowRight size={16} strokeWidth={1.75} />
      </button>
    {/if}
  </div>

  {#if app.showLog}
    <div class="log" in:fly={rise()}><LogPanel /></div>
  {:else if shown.length && !idek}
    <div class="servers">
      <span class="label">Join a server</span>
      <div class="chips">
        {#each shown as s (s.address + s.name)}
          <button class="chip" disabled={app.busy} title={`Start luka and join ${s.address}`} onclick={() => app.play(s.address)}>
            {#if s.icon}
              <img src={s.icon} alt="" width="32" height="32" draggable="false" />
            {:else}
              <span class="letter">{s.name.slice(0, 1).toUpperCase()}</span>
            {/if}
            <span class="server">{s.name}</span>
          </button>
        {/each}
      </div>
    </div>
  {:else if servers && !idek && app.selected}
    <div class="servers">
      <span class="label">New here?</span>
      <div class="chips">
        <button class="chip wide" disabled={app.busy} onclick={() => (app.dialog = { kind: "bring" })}>
          <span class="letter"><Import size={16} strokeWidth={1.75} /></span>
          <span class="server">Bring controls and servers from another client</span>
        </button>
      </div>
    </div>
  {/if}

  <div class="dock">
    <Picker label="Minecraft" options={versions} value={app.settings?.version ?? "1.8.9"} disabled={app.busy} onchange={chooseVersion} />
    {#if !idek}
      <Picker label="Renderer" options={renderers} value={renderer} disabled={app.busy} onchange={chooseRenderer} />
      {#if branches.length}
        <Picker label="Branch" options={branchChoices} value={app.settings?.branch ?? ""} disabled={app.busy} onchange={chooseBranch} />
      {/if}
    {/if}
    <p class="status" class:bad={app.manifestState === "error" && app.progress.phase === "idle"}>{status}</p>
    {#if app.showLog && app.lastCrash && app.progress.phase === "idle"}
      <button class="btn ghost" onclick={() => (app.dialog = { kind: "logs", crash: true })}>
        <Send size={16} strokeWidth={1.75} /> Send logs
      </button>
    {/if}
    <button class="tool" title="Open the game folder" aria-label="Open the game folder" onclick={() => api.openFolder("game").catch((e) => notify({ kind: "error", title: "Could not open the game folder", detail: message(e) }))}>
      <FolderOpen size={18} strokeWidth={1.75} />
    </button>
    <button class="tool" class:on={app.showLog} title={app.showLog ? "Hide the game log" : "Show the game log"} aria-label="Game log" aria-pressed={app.showLog} onclick={() => (app.showLog = !app.showLog)}>
      <SquareTerminal size={18} strokeWidth={1.75} />
    </button>
    <PlayButton />
  </div>
</section>

<style>
  .home {
    position: relative;
    height: 100%;
    display: flex;
    flex-direction: column;
    padding: 0 28px 28px 36px;
  }
  .figure {
    position: absolute;
    right: clamp(24px, 6vw, 120px);
    bottom: 80px; /* he stands on the bar */
  }
  .copy {
    position: relative;
    margin-top: 2px;
    max-width: 460px;
  }
  .hello {
    color: rgba(255, 255, 255, 0.72);
    font-size: 15px;
  }
  h1 {
    margin-top: 2px;
    font-size: 48px;
    font-weight: 700;
    line-height: 1.12;
    letter-spacing: -0.03em;
    color: #fff;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .news {
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: 100%;
    margin-top: 18px;
    padding: 8px 12px 8px 8px;
    border: 1px solid var(--glass-line);
    border-radius: 10px;
    background: var(--glass);
    text-align: left;
    transition: background var(--fast) var(--ease);
  }
  .news:hover {
    background: var(--glass-hover);
  }
  .news :global(svg) {
    flex-shrink: 0;
    color: var(--text-2);
  }
  .tag {
    flex-shrink: 0;
    padding: 2px 8px;
    border-radius: 6px;
    background: #fff;
    color: #14101f;
    font-size: 12px;
    font-weight: 600;
  }
  .note {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .servers {
    position: relative;
    margin-top: auto;
    margin-bottom: 18px;
    max-width: calc(100% - 300px);
  }
  .label {
    font-size: 13px;
    font-weight: 500;
    color: rgba(255, 255, 255, 0.8);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 8px;
    /* one row: a server that does not fit is left out, not squeezed */
    height: 48px;
    overflow: hidden;
  }
  .chip {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 48px;
    max-width: 190px;
    padding: 0 14px 0 8px;
    border: 1px solid var(--glass-line);
    border-radius: 12px;
    background: var(--glass);
    font-weight: 600;
    transition:
      background var(--fast) var(--ease),
      transform var(--fast) var(--ease);
  }
  .chip.wide {
    max-width: none;
  }
  .chip:hover:not(:disabled) {
    background: var(--glass-hover);
  }
  .chip:active:not(:disabled) {
    transform: scale(0.98);
  }
  .chip:disabled {
    opacity: 0.55;
  }
  .chip img,
  .letter {
    width: 32px;
    height: 32px;
    flex-shrink: 0;
    border-radius: 7px;
  }
  .chip img {
    image-rendering: pixelated;
  }
  .letter {
    display: grid;
    place-items: center;
    background: rgba(255, 255, 255, 0.12);
  }
  .server {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .log {
    flex: 1;
    min-height: 0;
    margin: 18px 0;
  }
  .dock {
    position: relative;
    display: flex;
    align-items: center;
    gap: 4px;
    height: 72px;
    padding: 0 10px;
    border: 1px solid var(--glass-line);
    border-radius: 18px;
    background: rgba(13, 10, 26, 0.82);
    flex-shrink: 0;
  }
  .copy:last-of-type + .dock,
  .copy + .dock {
    margin-top: auto;
  }
  .status {
    flex: 1;
    min-width: 0;
    padding: 0 12px;
    text-align: right;
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .status.bad {
    color: var(--warn);
  }
  .tool {
    width: 44px;
    height: 44px;
    display: grid;
    place-items: center;
    border: 0;
    border-radius: 10px;
    background: transparent;
    color: var(--text-2);
    transition:
      background var(--fast) var(--ease),
      color var(--fast) var(--ease);
  }
  .tool:hover,
  .tool.on {
    background: rgba(255, 255, 255, 0.09);
    color: #fff;
  }
  .dock > :global(.play) {
    margin-left: 6px;
  }
</style>

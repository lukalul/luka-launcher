<script lang="ts">
  // The same settings as the Java launcher (launcher.properties), laid out as label + control rows.
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Import from "@lucide/svelte/icons/import";
  import Wrench from "@lucide/svelte/icons/wrench";
  import Send from "@lucide/svelte/icons/send";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import { api, message } from "../lib/api";
  import { app } from "../lib/state.svelte";
  import { notify } from "../lib/notify.svelte";
  import Segmented from "../components/Segmented.svelte";

  const s = $derived(app.settings);
  const total = $derived(s?.totalMemoryMb ?? 0);
  const maxRam = $derived(total > 0 ? Math.max(2048, Math.min(8192, Math.floor(total / 512) * 512)) : 8192);

  let ram = $state(0);
  $effect(() => {
    if (s && ram === 0) ram = s.ramMb;
  });
  const ramWarn = $derived(total > 0 && ram > total * 0.75);
  const gb = (mb: number) => `${(mb / 1024).toFixed(mb % 1024 === 0 ? 0 : 1)} GB`;
  const fill = $derived(((Math.min(ram, maxRam) - 1024) / (maxRam - 1024)) * 100);

  /** Saves one setting; a failure is a notification with Retry (the control keeps what the player chose). */
  async function save(key: string, value: string, what: string) {
    try {
      app.settings = await api.setSetting(key, value);
    } catch (e) {
      notify({ kind: "error", title: `Could not save ${what}`, detail: message(e), action: { label: "Retry", run: () => save(key, value, what) } });
    }
  }

  const saveRam = () => save("ramMb", String(ram), "the memory setting");

  let args = $state<string | null>(null);
  let argsWarning = $state("");
  let argsTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    if (s && args === null) {
      args = s.javaArgs;
      argsWarning = s.javaArgsWarning;
    }
  });
  function onArgs() {
    clearTimeout(argsTimer);
    argsTimer = setTimeout(async () => {
      argsWarning = await api.javaArgsWarning(args ?? "").catch(() => argsWarning);
      await save("javaArgs", args ?? "", "the Java arguments");
    }, 400);
  }

  const setLaunch = (v: string) => save("onLaunch", v, "when the game starts");
  const setHitDelay = (v: string) => save("noHitDelay", v, "No hit delay");

  const open = (which: "game" | "launcher") =>
    api.openFolder(which).catch((e) => notify({ kind: "error", title: `Could not open the ${which} folder`, detail: message(e) }));

  const repairing = $derived(app.task === "repair" && app.progress.phase === "preparing");
  const repairPct = $derived(Math.round(Math.min(1, Math.max(0, app.progress.fraction)) * 100));

  let scroller: HTMLDivElement | undefined = $state();
  $effect(() => {
    if (app.demoScrollEnd && scroller) requestAnimationFrame(() => scroller && (scroller.scrollTop = scroller.scrollHeight));
  });
</script>

<section class="page">
  <header>
    <h1>Settings</h1>
    <p class="muted">Saved as you change them, in the same file the previous launcher used.</p>
  </header>

  {#if s}
    <div class="scroll" bind:this={scroller}>
      <div class="group">
        <h2 class="caption">Game</h2>

        <div class="row">
          <div class="label">
            <span class="title">Memory</span>
            <span class="desc">{total > 0 ? `This PC has ${gb(Math.round(total / 512) * 512)}. ` : ""}2 to 4 GB suits almost everyone.</span>
          </div>
          <div class="control ram">
            <input
              type="range"
              min="1024"
              max={maxRam}
              step="512"
              bind:value={ram}
              onchange={saveRam}
              style:--fill={`${fill}%`}
              aria-label="Memory for the game"
              disabled={app.busy}
            />
            <span class="value" class:warn={ramWarn}>{gb(ram)}</span>
          </div>
        </div>
        {#if ramWarn}
          <p class="note warn">That is more than three quarters of this PC's memory; the system and other programs may run short.</p>
        {/if}

        <div class="row">
          <div class="label">
            <span class="title">Java arguments</span>
            <span class="desc">Extra options for the game's Java, separated by spaces. Leave empty unless you know you need one.</span>
          </div>
          <div class="control wide">
            <input class="field mono" bind:value={args} oninput={onArgs} placeholder="-XX:+UseZGC" spellcheck="false" aria-label="Java arguments" />
          </div>
        </div>
        {#if argsWarning}
          <p class="note warn">{argsWarning}</p>
        {/if}

        <div class="row">
          <div class="label">
            <span class="title">Frame decoupling</span>
            <span class="desc">Draws frames without waiting for your screen, so the game runs at a higher FPS. The FPS number then also counts frames that never reach the screen. Off shows every frame. 1.8.9 and 1.7.10, from the next time you press Play.</span>
          </div>
          <div class="control">
            <Segmented
              label="Frame decoupling"
              options={[
                { value: "false", label: "Off" },
                { value: "true", label: "On" },
              ]}
              value={s.frameDecoupling ? "true" : "false"}
              onchange={(v) => save("frameDecoupling", v, "Frame decoupling")}
            />
          </div>
        </div>

        <div class="row">
          <div class="label">
            <span class="title">Old overlay support</span>
            <span class="desc">Lets overlays made for the original Minecraft work with luka Vulkan. 1.8.9 on Windows only. Leave it off unless you use one; servers may not allow some of them. Takes effect the next time you press Play.</span>
          </div>
          <div class="control">
            <Segmented
              label="Old overlay support"
              options={[
                { value: "false", label: "Off" },
                { value: "true", label: "On" },
              ]}
              value={s.oldOverlays ? "true" : "false"}
              onchange={(v) => save("oldOverlays", v, "Old overlay support")}
            />
          </div>
        </div>

        <div class="row">
          <div class="label">
            <span class="title">No hit delay</span>
            <span class="desc">1.8.9 only. Removes the short delay after a hit that misses. Some servers turn it on for everyone; others may see it as unfair. Takes effect the next time you press Play.</span>
          </div>
          <div class="control">
            <Segmented
              label="No hit delay"
              options={[
                { value: "false", label: "Off" },
                { value: "true", label: "On" },
              ]}
              value={s.noHitDelay ? "true" : "false"}
              onchange={setHitDelay}
            />
          </div>
        </div>
      </div>

      <div class="group">
        <h2 class="caption">Mods you can leave out</h2>
        <div class="row">
          <div class="label">
            <span class="title">Replays (SubFrame)</span>
            <span class="desc">Records your games and plays them back. The video editor needs it. Off removes the mod at the next Play, and it stays off after updates.</span>
          </div>
          <div class="control">
            <Segmented
              label="Replays (SubFrame)"
              options={[
                { value: "false", label: "Off" },
                { value: "true", label: "On" },
              ]}
              value={s.replays ? "true" : "false"}
              onchange={(v) => save("replays", v, "Replays (SubFrame)")}
            />
          </div>
        </div>
        <div class="row">
          <div class="label">
            <span class="title">Now Playing</span>
            <span class="desc">Shows the song that is playing in a box in the game. Off removes the mod at the next Play, and it stays off after updates.</span>
          </div>
          <div class="control">
            <Segmented
              label="Now Playing"
              options={[
                { value: "false", label: "Off" },
                { value: "true", label: "On" },
              ]}
              value={s.nowPlaying ? "true" : "false"}
              onchange={(v) => save("nowPlaying", v, "Now Playing")}
            />
          </div>
        </div>
        <div class="row">
          <div class="label">
            <span class="title">Schematics</span>
            <span class="desc">Shows a saved building as see-through blocks in the world, to build it by hand (1.8.9 only). Off removes the mod at the next Play, and it stays off after updates.</span>
          </div>
          <div class="control">
            <Segmented
              label="Schematics"
              options={[
                { value: "false", label: "Off" },
                { value: "true", label: "On" },
              ]}
              value={s.schematics ? "true" : "false"}
              onchange={(v) => save("schematics", v, "Schematics")}
            />
          </div>
        </div>
      </div>

      <div class="group">
        <h2 class="caption">Launcher</h2>
        <div class="row">
          <div class="label">
            <span class="title">When the game starts</span>
            <span class="desc">Hide brings the launcher back when the game closes. Close skips the crash help.</span>
          </div>
          <div class="control">
            <Segmented
              label="When the game starts"
              options={[
                { value: "keep", label: "Keep open" },
                { value: "hide", label: "Hide" },
                { value: "close", label: "Close" },
              ]}
              value={s.onLaunch}
              onchange={setLaunch}
            />
          </div>
        </div>
      </div>

      <div class="group">
        <h2 class="caption">Files and help</h2>
        <div class="row">
          <div class="label">
            <span class="title">Coming from another client?</span>
            <span class="desc">Bring your controls, servers and resource packs over from Minecraft, Lunar, Badlion, Feather, OneClient, AxolotlClient, Prism and others.</span>
          </div>
          <div class="control"><button class="btn" disabled={app.busy} onclick={() => (app.dialog = { kind: "bring" })}><Import size={14} strokeWidth={1.75} />Bring over</button></div>
        </div>
        <div class="row">
          <div class="label">
            <span class="title">Game folder</span>
            <span class="desc path">{s.gameDir}</span>
          </div>
          <div class="control"><button class="btn" onclick={() => open("game")}><FolderOpen size={14} strokeWidth={1.75} />Open</button></div>
        </div>
        <div class="row">
          <div class="label">
            <span class="title">Launcher folder</span>
            <span class="desc path">{s.launcherDir}</span>
          </div>
          <div class="control"><button class="btn" onclick={() => open("launcher")}><FolderOpen size={14} strokeWidth={1.75} />Open</button></div>
        </div>
        <div class="row">
          <div class="label">
            <span class="title">Repair game files</span>
            <span class="desc">{repairing ? `${app.progress.status} · ${repairPct}%` : "Checks every file and downloads broken or missing ones. Settings and worlds stay."}</span>
          </div>
          <div class="control">
            <button class="btn repair" disabled={app.busy} onclick={() => app.repair()}>
              {#if repairing}
                <span class="spinner" aria-hidden="true"></span>Repairing
              {:else}
                <Wrench size={14} strokeWidth={1.75} />Repair
              {/if}
            </button>
          </div>
        </div>
        <div class="row">
          <div class="label">
            <span class="title">Send logs</span>
            <span class="desc">Sends the logs luka's team needs to look into a problem. Nothing is sent unless you press Send.</span>
          </div>
          <div class="control"><button class="btn" onclick={() => (app.dialog = { kind: "logs" })}><Send size={14} strokeWidth={1.75} />Send logs</button></div>
        </div>
      </div>

      <div class="group">
        <h2 class="caption">About</h2>
        <div class="about">
          <div><span class="faint">Launcher</span><span>{app.info?.version ?? ""} (preview)</span></div>
          <div><span class="faint">luka</span><span>{app.manifest?.latest || "unknown"}</span></div>
          <div><span class="faint">Graphics card</span><span>{app.info?.gpu || "unknown"}</span></div>
        </div>
        <p class="desc legal">
          The Vulkan renderer is free software (AGPL-3.0) based on Astatine.
          <button class="link" onclick={() => api.openLink("https://github.com/lukalul/luka-vulkan")}>Source code <ExternalLink size={12} strokeWidth={1.75} /></button>
        </p>
        {#if app.info?.offer1211}
          <p class="desc legal">
            On 1.21.11 the Vulkan renderer is luka's modified VulkanMod (LGPL-3.0, based on VulkanMod by xCollateral).
            <button class="link" onclick={() => api.openLink("https://github.com/lukalul/vulkanmod-luka")}>Source code <ExternalLink size={12} strokeWidth={1.75} /></button>
          </p>
        {/if}
        <p class="desc legal">luka is not affiliated with Mojang or Microsoft.</p>
      </div>
    </div>
  {/if}
</section>

<style>
  .page {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    padding: 0 28px 20px 36px;
  }
  header p {
    margin-top: var(--s1);
  }
  .scroll {
    flex: 1;
    overflow: auto;
    padding: 0 22px var(--s5) 36px;
  }
  .group {
    max-width: 680px;
    padding-top: var(--s4);
  }
  .group h2 {
    margin-bottom: var(--s2);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s4);
    min-height: 64px;
    padding: 12px 0;
    border-bottom: 1px solid rgba(255, 255, 255, 0.08);
  }
  .label {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .title {
    font-weight: 500;
  }
  .desc {
    font-size: 12px;
    color: var(--text-3);
  }
  .path {
    font-family: var(--mono);
    font-size: 11.5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    user-select: text;
  }
  .control {
    flex-shrink: 0;
  }
  .control.wide {
    width: 300px;
  }
  .mono {
    font-family: var(--mono);
    font-size: 12px;
  }
  .note {
    font-size: 12px;
    padding: var(--s2) 0 0;
  }
  .note.warn {
    color: var(--warn);
  }
  /* the action buttons in the files rows share one width, so their edges line up */
  .control > .btn {
    min-width: 120px;
  }
  .spinner {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 2px solid var(--border-strong);
    border-top-color: var(--lavender);
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .ram {
    display: flex;
    align-items: center;
    gap: var(--s3);
  }
  .value {
    width: 52px;
    text-align: right;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .value.warn {
    color: var(--warn);
  }
  input[type="range"] {
    -webkit-appearance: none;
    appearance: none;
    width: 220px;
    height: 20px;
    background: transparent;
  }
  input[type="range"]::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: 2px;
    background: linear-gradient(to right, var(--accent) var(--fill), var(--border-strong) var(--fill));
  }
  input[type="range"]::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 16px;
    height: 16px;
    margin-top: -6px;
    border-radius: 50%;
    background: var(--text);
    border: 0;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.4);
    transition: transform var(--fast) var(--ease);
  }
  input[type="range"]:hover::-webkit-slider-thumb {
    transform: scale(1.1);
  }
  input[type="range"]:disabled {
    opacity: 0.5;
  }
  .about {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--s1) var(--s4);
    padding: 12px 0 var(--s2);
  }
  .about div {
    display: contents;
  }
  .about span:last-child {
    user-select: text;
  }
  .legal {
    padding-top: var(--s1);
    display: flex;
    align-items: center;
    gap: var(--s2);
  }
  .legal .link {
    font-size: 12px;
  }
</style>

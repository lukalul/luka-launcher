<script lang="ts">
  // The first screen: go on with a project, start a new one, or drop straight into a montage.
  import { onMount } from "svelte";
  import Plus from "@lucide/svelte/icons/plus";
  import Trash from "@lucide/svelte/icons/trash-2";
  import Swords from "@lucide/svelte/icons/swords";
  import Clapperboard from "@lucide/svelte/icons/clapperboard";
  import Download from "@lucide/svelte/icons/download";
  import { call, listen } from "../lib/bridge";
  import { ed, type Hello } from "../lib/store.svelte";
  import { newProject } from "../lib/types";
  import { FORMATS } from "../lib/formats";
  import { clock } from "../lib/timeline";

  interface Saved { file: string; modified: number; seconds: number; clips: number; width: number; height: number; cover?: string }
  let projects = $state.raw<Saved[] | null>(null);
  let format = $state(0);
  let name = $state("");
  let sure = $state("");
  let getting = $state(-1);
  const load = async () => (projects = (await ed.try(() => call<Saved[]>("projects"))) ?? []);
  onMount(() => { void load(); listen<number>("ffmpeg", (v) => (getting = v)); });

  async function create(tab: "media" | "montage" = "media") {
    const f = FORMATS[format], d = new Date();
    const fresh = tab === "montage" ? "Montage" : "Video";
    await ed.create(name.trim() || `${fresh} ${d.toLocaleDateString(undefined, { day: "numeric", month: "long" })}`, newProject(f.w, f.h, 60));
    ed.tab = tab;
  }
  async function install() {
    getting = 0;
    const h = await ed.try(() => call<Hello>("ffmpeg_install"));
    if (h) ed.hello = h;
    getting = -1;
  }
  async function look() {
    const h = await ed.try(() => call<Hello>("hello"));
    if (h) ed.hello = h;
    if (h && !h.ffmpeg) ed.say(h.ffmpegWithoutH264 ? "This FFmpeg still cannot write H.264 video" : "FFmpeg is still missing", true);
  }
</script>

<main>
  <section class="new">
    <h1>What are you making?</h1>
    <div class="formats">
      {#each FORMATS as f, i (f.name)}
        <button class:on={format === i} onclick={() => (format = i)}><span style:aspect-ratio={`${f.w}/${f.h}`} style:height={f.h > f.w ? "44px" : f.w === f.h ? "36px" : f.w / f.h > 2 ? "22px" : "30px"}></span><b>{f.name}</b><i>{f.hint}</i></button>
      {/each}
    </div>
    <input class="field" placeholder="Name (optional)" bind:value={name} onkeydown={(e) => e.key === "Enter" && create()} />
    <div class="go">
      <button class="btn primary" disabled={!!ed.hello && !ed.hello.ffmpeg} onclick={() => create()}><Plus size={16} /> New project</button>
      <button class="btn" disabled={!!ed.hello && !ed.hello.ffmpeg} onclick={() => create("montage")}><Swords size={15} /> Montage from my kills</button>
    </div>
    {#if ed.hello && !ed.hello.ffmpeg}
      <div class="need">
        {#if ed.hello.ffmpegWithoutH264}
          <b>Your system's FFmpeg cannot write H.264 video</b>
          <p>It was made without x264, the part that writes the video files (Fedora's ffmpeg-free is like that). luka can get a complete one from the Jellyfin project (about 60 MB, once) and keep it in its own folder.</p>
        {:else}
          <b>One thing is missing: FFmpeg</b>
          <p>It writes the video files. luka can get it for you from {ed.hello.linux ? "the Jellyfin project (about 60 MB, once)" : "its official Windows builds (about 100 MB, once)"}.</p>
        {/if}
        <button class="btn primary" disabled={getting >= 0} onclick={install}><Download size={14} /> {getting >= 0 ? `Downloading ${Math.round(getting * 100)}%` : "Get FFmpeg"}</button>
        {#if ed.hello.linux}
          <p class="own">Or install it yourself, then <button class="link" onclick={look}>look again</button>. Debian, Ubuntu, Mint: <code>sudo apt install ffmpeg</code>. Arch: <code>sudo pacman -S ffmpeg</code>. Fedora: <code>ffmpeg</code> from RPM Fusion.</p>
        {/if}
      </div>
    {:else if ed.hello && !ed.hello.versions.length}
      <div class="need"><b>luka is not installed here yet</b><p>Press Play in the launcher once. Recordings are encoded by the game itself.</p></div>
    {/if}
  </section>
  <section class="old">
    <h2>Your projects</h2>
    <div class="grid">
      {#each projects ?? [] as p (p.file)}
        <div class="project">
          <button class="open" onclick={() => ed.open(p.file)}>
            <span class="cover" style:background-image={p.cover ? `url("${p.cover}")` : ""}>{#if !p.cover}<Clapperboard size={24} strokeWidth={1.25} />{/if}<em>{clock(p.seconds)}</em></span>
            <b>{p.file}</b><i>{new Date(p.modified).toLocaleDateString(undefined, { day: "numeric", month: "short" })}, {p.clips} clip{p.clips === 1 ? "" : "s"}</i>
          </button>
          <button class="del" class:sure={sure === p.file} title="Delete" onblur={() => (sure = "")} onclick={async () => { if (sure !== p.file) return (sure = p.file); sure = ""; await ed.try(() => call("project_delete", { file: p.file })); void load(); }}>{#if sure === p.file}Delete?{:else}<Trash size={13} />{/if}</button>
        </div>
      {:else}
        {#if projects}<p class="none">Nothing here yet. Your edits save themselves and show up here.</p>{/if}
      {/each}
    </div>
  </section>
</main>

<style>
  main { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(360px, 440px) 1fr; }
  .new { padding: 48px 40px; border-right: 1px solid var(--border); background: var(--surface-1); overflow: auto; }
  h1 { margin-bottom: 24px; font-size: 24px; letter-spacing: -0.02em; }
  h2 { margin-bottom: 16px; font-size: 15px; }
  .formats { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; margin-bottom: 14px; }
  .formats button { display: flex; flex-direction: column; align-items: flex-start; justify-content: flex-end; height: 116px; padding: 12px; border: 1px solid var(--border-strong); border-radius: 10px; background: var(--surface-2); text-align: left; transition: background var(--fast) var(--ease), border-color var(--fast) var(--ease); }
  .formats button:hover { background: var(--surface-3); }
  .formats button.on { border-color: var(--accent); background: var(--accent-soft); }
  .formats span { margin-bottom: auto; border: 2px solid var(--text-3); border-radius: 4px; }
  .formats .on span { border-color: var(--lavender); }
  .formats i { font-style: normal; font-size: 11.5px; color: var(--text-2); }
  .field { height: 38px; margin-bottom: 14px; }
  .go { display: flex; gap: 8px; }
  .go .btn { flex: 1; height: 40px; }
  .need { margin-top: 24px; padding: 14px 16px; border: 1px solid rgba(242, 169, 59, 0.35); border-radius: 10px; background: rgba(242, 169, 59, 0.07); font-size: 12.5px; }
  .need p { margin: 4px 0 10px; color: var(--text-2); }
  .need .own { margin: 10px 0 0; }
  .need code { color: var(--text); user-select: text; }
  .old { padding: 48px 40px; overflow: auto; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(210px, 1fr)); gap: 18px; }
  .project { position: relative; }
  .open { display: block; width: 100%; padding: 0; border: 0; background: none; text-align: left; }
  .cover { position: relative; display: grid; place-items: center; aspect-ratio: 16/9; margin-bottom: 8px; border-radius: 8px; background: var(--surface-2) center/contain no-repeat; color: var(--text-3); box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.06); }
  .open:hover .cover { box-shadow: 0 0 0 2px var(--accent); }
  .cover em { position: absolute; right: 6px; bottom: 6px; padding: 1px 6px; border-radius: 4px; background: rgba(8, 6, 11, 0.8); font-style: normal; font-size: 11px; color: #fff; }
  .open b { display: block; font-size: 13px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .open i { font-style: normal; font-size: 11.5px; color: var(--text-3); }
  .del { position: absolute; top: 6px; right: 6px; min-width: 26px; height: 26px; display: grid; place-items: center; border: 0; border-radius: 6px; background: rgba(8, 6, 11, 0.8); color: var(--text-2); font-size: 11.5px; opacity: 0; }
  .project:hover .del, .del:focus-visible, .del.sure { opacity: 1; }
  .del:hover, .del.sure { color: var(--danger); }
  .del.sure { padding: 0 8px; }
  .none { grid-column: 1/-1; color: var(--text-3); }
</style>

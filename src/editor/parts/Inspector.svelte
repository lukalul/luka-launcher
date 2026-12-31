<script lang="ts">
  // The right side: everything about the selected clip.
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Trash from "@lucide/svelte/icons/trash-2";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Diamond from "@lucide/svelte/icons/diamond";
  import Plus from "@lucide/svelte/icons/plus";
  import Swords from "@lucide/svelte/icons/swords";
  import { ed } from "../lib/store.svelte";
  import { ANIMS, fxType, HITS, TRANSITIONS } from "../lib/fx";
  import { FONTS } from "../lib/text";
  import { clamp, valueAt, whenOf } from "../lib/frame";
  import { pointsOf, setKeyed } from "../lib/keys";
  import { player } from "../lib/player";
  import { clipName, clock } from "../lib/timeline";
  import type { Cast, Clip, Fx, Prop, TextSpec } from "../lib/types";
  import Slider from "./Slider.svelte";
  import Ramp from "./Ramp.svelte";
  import SyncHits from "./SyncHits.svelte";
  import Players from "./Players.svelte";

  const c = $derived(ed.focus);
  const m = $derived(c?.media ? ed.media.get(c.media) : undefined);
  const track = $derived(c && ed.trackOf(c));
  const sound = $derived(ed.chosen.find((x) => ed.trackOf(x)?.kind === "audio"));
  const t = $derived(c ? clamp(ed.time - c.start, 0, c.dur) : 0);
  const moving = $derived(!!c && (c.kind !== "media" || m?.kind === "image"));
  let shut = $state<Record<string, boolean>>({ look: true, players: true, anim: true });
  /** which sections show everything */
  let wide = $state<Record<string, boolean>>({});
  const points = $derived(c ? pointsOf(c).filter((k) => k >= -0.001 && k <= c.dur + 0.001) : []);
  const here = $derived(c ? points.find((k) => Math.abs(k - t) < 0.012) : undefined);
  const moved = $derived(!!c && (c.x !== 0 || c.y !== 0 || c.rot !== 0 || c.opacity !== 1 || c.flip || c.blend !== 0 || c.fit === "fill"));

  const live = (f: (x: Clip) => void, only?: "video" | "audio") => ed.change(f, only, true);
  const now = (f: (x: Clip) => void, only?: "video" | "audio") => ed.change(f, only);
  const settle = () => ed.settle();
  const setProp = (p: Prop, v: number) => live((x) => setKeyed(x, p, clamp(ed.time - x.start, 0, x.dur), v), "video");
  const text = (o: Partial<TextSpec>, l = false) => (l ? live : now)((x) => { if (x.text) Object.assign(x.text, o); });
  const knob = (f: Fx, k: string, v: number) => live((x) => { const g = x.fx.find((y) => y.id === f.id); if (g) g.p[k] = v; });

  const ramps: { name: string; p: { t: number; v: number }[] }[] = [
    { name: "Slow in the middle", p: [{ t: 0, v: 1.6 }, { t: 0.35, v: 1.6 }, { t: 0.45, v: 0.35 }, { t: 0.65, v: 0.35 }, { t: 0.78, v: 1.4 }, { t: 1, v: 1.4 }] },
    { name: "Speed up", p: [{ t: 0, v: 0.4 }, { t: 0.5, v: 0.8 }, { t: 1, v: 2.4 }] },
    { name: "Slow down", p: [{ t: 0, v: 2.4 }, { t: 0.5, v: 0.8 }, { t: 1, v: 0.35 }] },
  ];
  function onKills() {
    now((x) => {
      const list = (ed.media.get(x.media ?? "")?.kills ?? []).map((k) => whenOf(x, k.t)).filter((v): v is number => v !== null).map((v) => v / x.dur);
      if (!list.length || ed.media.get(x.media ?? "")?.kind === "image") return;
      const k = 0.35 / x.dur, pts: { t: number; v: number }[] = [{ t: 0, v: 1.3 }];
      for (const q of list) for (const [d, v] of [[-k, 1.3], [-k * 0.25, 0.4], [k * 0.9, 0.4], [k * 1.8, 1.3]] as const) { const at = clamp(q + d, 0.001, 0.999); if (at > pts[pts.length - 1].t + 0.002) pts.push({ t: at, v }); }
      pts.push({ t: 1, v: 1.3 });
      x.ramp = pts;
      ed.keepInside(x);
    });
  }

  const look = $derived(c?.look ?? {});
  let draftLook = $state<Record<string, string> | null>(null);
  const shown = $derived(draftLook ?? look);
  $effect(() => { void c?.id; draftLook = null; });
  function setLook(k: string, v: string | null) {
    const n = { ...shown };
    if (v === null) delete n[k]; else n[k] = v;
    draftLook = n;
  }
  const lookChanged = $derived(draftLook !== null && JSON.stringify(Object.entries(draftLook).sort()) !== JSON.stringify(Object.entries(look).sort()));
  function applyLook() {
    const n = draftLook ?? {};
    // the whole recording, so all its clips look the same and only one preview is encoded
    ed.edit((p) => { for (const x of p.events) if (x.media === c?.media) { if (Object.keys(n).length) x.look = { ...n }; else delete x.look; } });
    draftLook = null;
  }
  /** changed players that are not applied yet, per clip: they are still there after a look at another clip */
  let casts = $state.raw<Record<string, Cast>>({});
  const HIDE = [["hide.hud", "HUD"], ["hide.chat", "Chat"], ["hide.scoreboard", "Scoreboard"], ["hide.nametags", "Name tags"], ["hide.crosshair", "Crosshair"], ["hide.hand", "Hand"]];
  const TIMES = [["", "As recorded"], ["1000", "Morning"], ["6000", "Noon"], ["12500", "Sunset"], ["18000", "Night"]];
</script>

{#snippet head(id: string, title: string, reset?: () => void)}
  <div class="head"><button onclick={() => (shut[id] = !shut[id])} aria-expanded={!shut[id]}><ChevronDown size={14} class={shut[id] ? "turned" : ""} />{title}</button>{#if reset && !shut[id]}<button class="reset" title="Back to how it was" onclick={reset}><RotateCcw size={12} /></button>{/if}</div>
{/snippet}
{#snippet more(id: string, changed = false)}
  <button class="more" aria-expanded={!!wide[id]} onclick={() => (wide[id] = !wide[id])}><ChevronDown size={13} />{wide[id] ? "Less" : "More"}{#if changed && !wide[id]}<i title="Something in here is changed"></i>{/if}</button>
{/snippet}

<aside class="inspector">
  {#if !c}
    <div class="title"><b>Whole video</b><span>{ed.length ? "Select a clip to change only that clip" : "Nothing in it yet"}</span></div>
    {#if !ed.length}
      <ol class="steps"><li><b>Add clips</b>Drag recordings from the left to the timeline.</li><li><b>Cut</b>Move the white line and press Split. Drag the ends of a clip to make it shorter.</li><li><b>Export</b>The button at the top makes the video file.</li></ol>
    {/if}
    <div class="section">
      <Slider label="Volume" value={ed.project.gain} min={0} max={2} def={1} unit="%" mult={100} oninput={(v) => ed.live((p) => (p.gain = v))} ondone={settle} />
      <label class="row"><span>Motion blur</span>
        <select value={String(ed.project.blur.frames)} onchange={(e) => { const v = +e.currentTarget.value; ed.edit((p) => (p.blur.frames = v)); }}>
          <option value="1">Off</option><option value="4">Light</option><option value="8">Medium</option><option value="16">Smooth</option><option value="32">Best</option>
        </select></label>
      {#if ed.project.blur.frames > 1}
        <Slider label="Blur amount" value={ed.project.blur.amount} min={0.1} max={2} def={1} unit="%" mult={100} oninput={(v) => ed.live((p) => (p.blur.amount = v))} ondone={settle} />
        <p class="note">You see the blur in the exported video, not here. Exporting takes longer with it.</p>
      {/if}
      <div class="row"><span>Shape</span><button class="btn small" onclick={() => (ed.dialog = "project")}>{ed.project.width}×{ed.project.height}</button></div>
    </div>
  {:else}
    <div class="title"><b>{clipName(c, m)}</b><span>{ed.selected.length > 2 || (ed.selected.length === 2 && !c.link) ? `${ed.selected.length} clips` : `${clock(c.dur, true)} long`}</span></div>

    {#if c.kind === "text" && c.text}
      <div class="section">{@render head("text", "Text")}
        {#if !shut.text}
          <textarea class="field" rows="2" value={c.text.text} oninput={(e) => text({ text: e.currentTarget.value }, true)} onblur={settle}></textarea>
          <div class="pair">
            <select value={c.text.font} onchange={(e) => text({ font: e.currentTarget.value })} aria-label="Font">{#each FONTS as f (f)}<option value={f} style:font-family={f}>{f.replace(" Variable", "")}</option>{/each}</select>
            <button class="mini" class:on={c.text.bold} onclick={() => text({ bold: !c!.text!.bold })}><b>B</b></button>
            <button class="mini" class:on={c.text.italic} onclick={() => text({ italic: !c!.text!.italic })}><i>I</i></button>
          </div>
          <Slider label="Size" value={c.text.size} min={0.02} max={0.6} step={0.005} def={0.12} unit="%" mult={100} oninput={(v) => text({ size: v }, true)} ondone={settle} />
          <div class="row"><span>Color</span><input type="color" value={c.text.color} oninput={(e) => text({ color: e.currentTarget.value }, true)} onchange={settle} /></div>
          {@render more("text", c.text.spacing !== 0 || c.text.box > 0)}
          {#if wide.text}
          <Slider label="Spacing" value={c.text.spacing} min={-0.1} max={0.6} def={0} unit="%" mult={100} oninput={(v) => text({ spacing: v }, true)} ondone={settle} />
          <div class="row outline"><Slider label="Outline" value={c.text.stroke} min={0} max={0.3} def={0.08} unit="%" mult={100} oninput={(v) => text({ stroke: v }, true)} ondone={settle} /><input type="color" aria-label="Outline color" value={c.text.strokeColor} oninput={(e) => text({ strokeColor: e.currentTarget.value }, true)} onchange={settle} /></div>
          <div class="row outline"><Slider label="Box" value={c.text.box} min={0} max={1} def={0} unit="%" mult={100} oninput={(v) => text({ box: v }, true)} ondone={settle} /><input type="color" aria-label="Box color" value={c.text.boxColor} oninput={(e) => text({ boxColor: e.currentTarget.value }, true)} onchange={settle} /></div>
          <Slider label="Shadow" value={c.text.shadow} min={0} max={1} def={0.35} unit="%" mult={100} oninput={(v) => text({ shadow: v }, true)} ondone={settle} />
          {/if}
        {/if}
      </div>
    {/if}
    {#if c.kind === "solid"}
      <div class="section"><div class="row"><span>Color</span><input type="color" value={c.color} oninput={(e) => { const v = e.currentTarget.value; live((x) => (x.color = v)); }} onchange={settle} /></div></div>
    {/if}

    {#if c.kind === "media" && !moving}
      <div class="section">{@render head("speed", "Speed", () => ed.setSpeed(1))}
        {#if !shut.speed}
          <div class="chips even">
            {#each [0.25, 0.5, 1, 2] as v (v)}<button class:on={!c.ramp && Math.abs(c.speed - v) < 0.001} onclick={() => ed.setSpeed(v)}>{v}×</button>{/each}
          </div>
          {#if m?.kills.length}<button class="btn wide" onclick={onKills}><Swords size={13} /> Slow down on every kill</button>{/if}
          {#if c.ramp}
            <Ramp points={c.ramp} kills={(m?.kills ?? []).map((k) => whenOf(c!, k.t)).filter((v): v is number => v !== null).map((v) => v / c!.dur)} oninput={(p) => ed.setRamp(p, true)} ondone={settle} />
            <button class="btn wide" onclick={() => ed.setRamp(undefined)}>One speed for the whole clip</button>
          {/if}
          {@render more("speed", !c.ramp && ![0.25, 0.5, 1, 2].some((v) => Math.abs(c!.speed - v) < 0.001))}
          {#if wide.speed}
            {#if !c.ramp}<Slider label="Speed" value={c.speed} min={0.05} max={4} def={1} unit="%" mult={100} oninput={(v) => ed.setSpeed(v, true)} ondone={settle} />{/if}
            <p class="note">Speed that changes inside the clip:</p>
            <div class="chips">{#each ramps as r (r.name)}<button onclick={() => ed.setRamp(structuredClone(r.p))}>{r.name}</button>{/each}</div>
          {/if}
        {/if}
      </div>
    {/if}

    {#if sound}
      <div class="section">{@render head("sound", "Sound", () => now((x) => Object.assign(x, { gain: 1, fadeIn: 0, fadeOut: 0 }), "audio"))}
        {#if !shut.sound}
          <Slider label="Volume" value={sound.gain} min={0} max={2} def={1} unit="%" mult={100} oninput={(v) => live((x) => (x.gain = v), "audio")} ondone={settle} />
          {@render more("sound", sound.fadeIn > 0 || sound.fadeOut > 0)}
          {#if wide.sound}
          <Slider label="Fade in" value={sound.fadeIn} min={0} max={Math.min(10, sound.dur)} def={0} unit=" s" oninput={(v) => live((x) => (x.fadeIn = Math.min(v, x.dur)), "audio")} ondone={settle} />
          <Slider label="Fade out" value={sound.fadeOut} min={0} max={Math.min(10, sound.dur)} def={0} unit=" s" oninput={(v) => live((x) => (x.fadeOut = Math.min(v, x.dur)), "audio")} ondone={settle} />
          {/if}
          {#if ed.media.get(sound.media ?? "")?.kind === "audio"}<button class="btn wide" onclick={() => ed.markBeats(ed.media.get(sound!.media!)!)}>Mark the beats of this song</button>{/if}
        {/if}
      </div>
      {#if ed.media.get(sound.media ?? "")?.kind === "audio"}
        <div class="section">{@render head("sync", "Put hits on the beat")}
          {#if !shut.sync}<SyncHits />{/if}
        </div>
      {/if}
    {/if}

    {#if track?.kind === "video"}
      <div class="section">{@render head("place", "Zoom and move", () => now((x) => Object.assign(x, { x: 0, y: 0, scale: 1, rot: 0, opacity: 1, keys: undefined, flip: false, blend: 0 }), "video"))}
        {#if !shut.place}
          <Slider label="Zoom" value={valueAt(c, "scale", t)} min={0.05} max={4} def={1} unit="%" mult={100} oninput={(v) => setProp("scale", v)} ondone={settle} />
          <div class="points">
            <div class="phead"><b>Camera points</b>
              {#if here !== undefined}<button class="btn small" onclick={() => ed.removePoint(c!.id, here!)}><Trash size={12} /> Remove point</button>
              {:else}<button class="btn small" class:primary={!points.length} onclick={() => ed.addPoint()}><Plus size={12} /> Add point</button>{/if}</div>
            {#if points.length}
              <div class="chips">{#each points as k, i (i)}<button class:on={here === k} title="Go to this point" onclick={() => { ed.playing = false; ed.seek(c!.start + k); player.jumped(); ed.point = { id: c!.id, t: k }; }}><Diamond size={10} fill="currentColor" />{clock(k, true)}</button>{/each}</div>
              <p class="note">{here !== undefined ? "You are on a point: zoom or move the picture to change it." : points.length === 1 ? "Now move the white line and zoom or move the picture. That makes the second point." : "Zooming or moving the picture here adds a point."}</p>
            {:else}
              <p class="note">A point keeps how the picture looks at the white line. With two or more, the picture glides from one to the next.</p>
            {/if}
          </div>
          {@render more("place", moved)}
          {#if wide.place}
          <Slider label="Left, right" value={valueAt(c, "x", t)} min={-1} max={1} step={0.001} def={0} unit="%" mult={100} oninput={(v) => setProp("x", v)} ondone={settle} />
          <Slider label="Up, down" value={valueAt(c, "y", t)} min={-1} max={1} step={0.001} def={0} unit="%" mult={100} oninput={(v) => setProp("y", v)} ondone={settle} />
          <Slider label="Turn" value={valueAt(c, "rot", t)} min={-180} max={180} step={0.5} def={0} unit="°" oninput={(v) => setProp("rot", v)} ondone={settle} />
          <Slider label="See-through" value={1 - valueAt(c, "opacity", t)} min={0} max={1} def={0} unit="%" mult={100} oninput={(v) => setProp("opacity", 1 - v)} ondone={settle} />
          {#if c.kind === "media"}<label class="row"><span>Black edges</span><select value={c.fit} onchange={(e) => { const v = e.currentTarget.value as "fit"; now((x) => (x.fit = v), "video"); }}><option value="fit">Show the whole picture</option><option value="fill">Fill the video</option></select></label>{/if}
          <label class="row"><span>Mix with below</span><select value={String(c.blend)} onchange={(e) => { const v = +e.currentTarget.value; now((x) => (x.blend = v), "video"); }}><option value="0">Normal</option><option value="1">Add light</option><option value="2">Screen</option><option value="3">Multiply</option></select></label>
          <label class="row"><span>Mirror</span><input class="switch" type="checkbox" checked={c.flip} onchange={() => now((x) => (x.flip = !x.flip), "video")} /></label>
          {/if}
        {/if}
      </div>
    {/if}

    {#if track?.kind === "video"}
      {#if c.fx.length}
        <div class="section">{@render head("fx", "Effects")}
          {#if !shut.fx}
            {#each c.fx as f (f.id)}
              {@const type = fxType(f.type)}
              <div class="effect" class:dim={!f.on}>
                <div class="fxhead"><b>{type?.name}</b>
                  <button title={f.on ? "Turn off" : "Turn on"} onclick={() => now((x) => { const g = x.fx.find((y) => y.id === f.id); if (g) g.on = !g.on; })}>{#if f.on}<Eye size={13} />{:else}<EyeOff size={13} />{/if}</button>
                  <button title="Remove" onclick={() => now((x) => (x.fx = x.fx.filter((y) => y.id !== f.id)))}><Trash size={13} /></button></div>
                {#if type?.hits}<label class="row"><span>When</span><select value={f.at ?? "start"} onchange={(e) => { const v = e.currentTarget.value; now((x) => { const g = x.fx.find((y) => y.id === f.id); if (g) g.at = v; }); }}>{#each HITS as h (h.value)}<option value={h.value}>{h.label}</option>{/each}</select></label>{/if}
                {#each type?.knobs ?? [] as k (k.key)}
                  {#if !(k.key === "len" && f.at === "always")}<Slider label={k.label} value={f.p[k.key] ?? k.def} min={k.min} max={k.max} step={k.step} def={k.def} unit={k.unit === "%" ? "%" : k.unit === "s" ? " s" : ""} mult={k.unit === "%" ? 100 : 1} oninput={(v) => knob(f, k.key, v)} ondone={settle} />{/if}
                {/each}
              </div>
            {/each}
          {/if}
        </div>
      {:else}
        <div class="section"><button class="btn wide" onclick={() => (ed.tab = "effects")}><Plus size={13} /> Add an effect</button></div>
      {/if}

      <div class="section">{@render head("anim", "Start and end")}
        {#if !shut.anim}
          {#if (ed.overlaps.get(c.id)?.before ?? 0) > 0}
            <label class="row"><span>Transition</span><select value={c.trans} onchange={(e) => ed.setTransition(e.currentTarget.value)}>{#each TRANSITIONS as x (x.id)}<option value={x.id}>{x.name}</option>{/each}</select></label>
          {:else}
            <Slider label="Fade in" value={c.fadeIn} min={0} max={Math.min(5, c.dur)} def={0} unit=" s" oninput={(v) => live((x) => (x.fadeIn = Math.min(v, x.dur)), "video")} ondone={settle} />
          {/if}
          {#if !ed.overlaps.get(c.id)?.after}<Slider label="Fade out" value={c.fadeOut} min={0} max={Math.min(5, c.dur)} def={0} unit=" s" oninput={(v) => live((x) => (x.fadeOut = Math.min(v, x.dur)), "video")} ondone={settle} />{/if}
          <label class="row"><span>Comes in</span><select value={c.animIn} onchange={(e) => { const v = e.currentTarget.value; now((x) => (x.animIn = v), "video"); }}>{#each ANIMS as a (a.id)}<option value={a.id}>{a.name}</option>{/each}</select></label>
          <label class="row"><span>Goes out</span><select value={c.animOut} onchange={(e) => { const v = e.currentTarget.value; now((x) => (x.animOut = v), "video"); }}>{#each ANIMS as a (a.id)}<option value={a.id}>{a.name}</option>{/each}</select></label>
          {#if c.animIn !== "none" || c.animOut !== "none"}<Slider label="Length" value={c.animLen} min={0.05} max={2} def={0.35} unit=" s" oninput={(v) => live((x) => (x.animLen = v), "video")} ondone={settle} />{/if}
        {/if}
      </div>

      {#if m?.kind === "replay"}
        <div class="section">{@render head("players", "Players")}
          {#if !shut.players}<Players clip={c} media={m} bind:drafts={casts} />{/if}
        </div>
        <div class="section">{@render head("look", "How the game looks")}
          {#if !shut.look}
            <p class="note">Click what should not be seen. The clip is drawn again when you apply.</p>
            <div class="chips">{#each HIDE as [k, n] (k)}<button class:off={shown[k] === "true"} title={shown[k] === "true" ? "Hidden" : "Shown"} onclick={() => setLook(k, shown[k] === "true" ? null : "true")}>{n}</button>{/each}</div>
            <Slider label="View angle" value={+(shown["look.fov"] ?? 70)} min={30} max={110} step={1} def={70} unit="°" oninput={(v) => setLook("look.fov", String(v))} />
            <label class="row"><span>Time of day</span><select value={shown["look.time"] ?? ""} onchange={(e) => setLook("look.time", e.currentTarget.value || null)}>{#each TIMES as [v, n] (v)}<option value={v}>{n}</option>{/each}</select></label>
            <label class="row"><span>Brightness</span><select value={shown["look.brightness"] ?? ""} onchange={(e) => setLook("look.brightness", e.currentTarget.value || null)}><option value="">As recorded</option><option value="50">Medium</option><option value="100">Bright</option><option value="full">Full bright</option></select></label>
            <label class="row"><span>View bobbing</span><select value={shown["look.bobbing"] ?? ""} onchange={(e) => setLook("look.bobbing", e.currentTarget.value || null)}><option value="">As recorded</option><option value="on">On</option><option value="off">Off</option></select></label>
            <label class="row"><span>Clear weather</span><input class="switch" type="checkbox" checked={shown["look.weather"] === "clear"} onchange={(e) => setLook("look.weather", e.currentTarget.checked ? "clear" : null)} /></label>
            {#each [["volume.game", "Game sound"], ["volume.desktop", "PC sound"], ["volume.mic", "Microphone"]] as [k, n] (k)}<Slider label={n} value={+(shown[k] ?? 1)} min={0} max={2} def={1} unit="%" mult={100} oninput={(v) => setLook(k, Math.abs(v - 1) < 0.005 ? null : v.toFixed(2))} />{/each}
            <div class="pair"><button class="btn primary" disabled={!lookChanged} onclick={applyLook}>Apply</button><button class="btn" disabled={!Object.keys(shown).length} onclick={() => { draftLook = {}; }}>As recorded</button></div>
          {/if}
        </div>
      {/if}
    {/if}
  {/if}
</aside>

<style>
  .inspector { height: 100%; overflow: hidden auto; background: var(--surface-1); border-left: 1px solid var(--border); }
  .title { padding: 11px 14px; border-bottom: 1px solid var(--border); }
  .title b { display: block; font-size: 13px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .title span { font-size: 11.5px; color: var(--text-3); font-variant-numeric: tabular-nums; }
  .section { padding: 10px 14px 12px; border-bottom: 1px solid var(--border); }
  .head { display: flex; justify-content: space-between; margin: 0 -4px 4px; }
  .head button { display: flex; align-items: center; gap: 5px; padding: 3px 4px; border: 0; background: none; font-size: 13px; font-weight: 600; color: var(--text); }
  .head .reset { padding: 3px 6px; border-radius: 6px; }
  .head .reset:hover { background: var(--surface-2); }
  .head :global(svg) { transition: transform var(--fast) var(--ease); color: var(--text-3); }
  .head :global(.turned) { transform: rotate(-90deg); }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 30px; font-size: 12px; color: var(--text-2); }
  .row.outline > :global(.row) { flex: 1; min-width: 0; }
  .row.outline > :global(.row input[type="range"]) { width: 40px; }
  .row.outline > :global(.row .label) { width: 50px; }
  select { min-width: 0; flex: 1; max-width: 170px; }
  input[type="color"] { width: 30px; flex: none !important; height: 22px; padding: 0; border: 1px solid var(--border-strong); border-radius: 6px; background: none; }
  .pair { display: flex; gap: 6px; margin: 6px 0; }
  .pair .btn { flex: 1; }
  .mini { width: 30px; height: 28px; display: grid; place-items: center; flex-shrink: 0; border: 1px solid var(--border-strong); border-radius: 6px; background: var(--surface-2); color: var(--text-2); }
  .mini.on { color: var(--on-accent); background: var(--accent); border-color: transparent; }
  textarea { height: auto; padding: 7px 9px; resize: vertical; margin-bottom: 6px; user-select: text; }
  .chips { display: flex; flex-wrap: wrap; gap: 5px; margin: 6px 0; }
  .chips button { height: 26px; padding: 0 9px; border: 1px solid var(--border-strong); border-radius: 6px; background: var(--surface-2); color: var(--text-2); font-size: 12px; }
  .chips button:hover { color: var(--text); background: var(--surface-3); }
  .chips button.on { color: var(--text); border-color: var(--accent-line); background: var(--accent-soft); }
  .chips button.off { color: var(--text-3); text-decoration: line-through; background: transparent; }
  .chips.even { display: grid; grid-template-columns: repeat(4, 1fr); }
  .chips.even button { padding: 0; }
  .points { margin: 6px 0; padding: 8px 10px; border-radius: 8px; background: var(--surface-2); }
  .phead { display: flex; align-items: center; justify-content: space-between; min-height: 26px; }
  .phead b { font-size: 12px; }
  .points .chips button { display: inline-flex; align-items: center; gap: 5px; background: var(--surface-1); font-variant-numeric: tabular-nums; }
  .points .note { margin-bottom: 0; }
  .btn.small { height: 26px; padding: 0 9px; font-size: 12px; }
  .btn.small:not(.primary) { background: var(--surface-3); }
  .steps { margin: 0; padding: 12px 14px 4px; border-bottom: 1px solid var(--border); list-style: none; counter-reset: n; }
  .steps li { position: relative; margin-bottom: 12px; padding-left: 30px; font-size: 12px; color: var(--text-3); counter-increment: n; }
  .steps li::before { content: counter(n); position: absolute; left: 0; top: 0; width: 20px; height: 20px; border-radius: 6px; background: var(--surface-3); color: var(--text); font-weight: 600; line-height: 20px; text-align: center; }
  .steps b { display: block; font-size: 12.5px; color: var(--text); }
  .effect { margin: 0 -6px 6px; padding: 5px 8px 7px; border-radius: 8px; background: var(--surface-2); }
  .effect.dim { opacity: 0.55; }
  .fxhead { display: flex; align-items: center; height: 26px; }
  .fxhead b { flex: 1; font-size: 12px; font-weight: 600; }
  .fxhead button { display: grid; place-items: center; width: 24px; height: 24px; border: 0; background: none; color: var(--text-3); }
  .fxhead button:hover { color: var(--text); }
  .wide { width: 100%; margin-top: 6px; }
  .note { margin: 4px 0 6px; font-size: 11.5px; color: var(--text-3); line-height: 1.45; }
</style>

<script module lang="ts">
  import { api } from "../lib/api";
  // one request per account per launcher run (the backend keeps a copy for 6 hours as well)
  const skins = new Map<string, Promise<string | null>>();
  function skinOf(uuid: string): Promise<string | null> {
    let p = skins.get(uuid);
    if (!p) {
      p = api.accountSkin(uuid).catch(() => null);
      skins.set(uuid, p);
    }
    return p;
  }
</script>

<script lang="ts">
  // Microsoft accounts show their real skin's face and hat layer (2026-12-03, owner: "skin grabbing no work"); offline
  // accounts, or a skin that cannot be had, get a blocky 8x8 head drawn here, its colours from the account's UUID.
  let { seed, size = 32, microsoft = false }: { seed: string; size?: number; microsoft?: boolean } = $props();

  let skin = $state<string | null>(null);
  $effect(() => {
    skin = null;
    if (!microsoft) return;
    const want = seed;
    skinOf(want).then((url) => {
      if (want === seed) skin = url;
    });
  });

  const HAIR = ["#2f2219", "#4a2f1c", "#6b4527", "#23232b", "#8a6a3c", "#5a2b22"];
  const SKIN = [
    ["#d7a57f", "#c08e69"],
    ["#c4936b", "#ad7d57"],
    ["#a8754f", "#91623f"],
    ["#7d5236", "#6a442b"],
  ];
  const EYES = ["#4a6fb5", "#5b4332", "#3f7a5a", "#6a5aa8"];

  // H hair, S skin, s shade, W eye white, E iris, M mouth
  const FACE = ["HHHHHHHH", "HHHHHHHH", "HSSSSSSH", "SSSSSSSS", "SWESSEWS", "SSSssSSS", "SSMMMMSS", "SSSSSSSS"];

  function hash(text: string) {
    let h = 2166136261;
    for (const c of text) h = Math.imul(h ^ c.charCodeAt(0), 16777619);
    return h >>> 0;
  }

  const pixels = $derived.by(() => {
    const h = hash(seed);
    const [skin, shade] = SKIN[(h >>> 3) % SKIN.length];
    const colour: Record<string, string> = {
      H: HAIR[h % HAIR.length],
      S: skin,
      s: shade,
      W: "#f2eee8",
      E: EYES[(h >>> 7) % EYES.length],
      M: shade,
    };
    const out: { x: number; y: number; fill: string }[] = [];
    FACE.forEach((row, y) => [...row].forEach((k, x) => out.push({ x, y, fill: colour[k] })));
    return out;
  });
</script>

<span class="av" style:width={`${size}px`} style:height={`${size}px`} aria-hidden="true">
  {#if skin}
    <!-- the skin is 64 wide: the face is at 8,8 and the hat layer at 40,8, both 8x8 -->
    <span class="layer" style:background-image={`url(${skin})`} style:background-size={`${size * 8}px auto`} style:background-position={`${-size}px ${-size}px`}></span>
    <span class="layer" style:background-image={`url(${skin})`} style:background-size={`${size * 8}px auto`} style:background-position={`${-size * 5}px ${-size}px`}></span>
  {:else}
    <svg viewBox="0 0 8 8" width={size} height={size} shape-rendering="crispEdges">
      {#each pixels as p (p.x * 8 + p.y)}
        <rect x={p.x} y={p.y} width="1.02" height="1.02" fill={p.fill} />
      {/each}
    </svg>
  {/if}
</span>

<style>
  .av {
    flex-shrink: 0;
    display: block;
    overflow: hidden;
    border-radius: var(--radius);
    position: relative;
  }
  .av svg {
    display: block;
  }
  .layer {
    position: absolute;
    inset: 0;
    background-repeat: no-repeat;
    image-rendering: pixelated;
  }
  .av::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.07);
  }
</style>

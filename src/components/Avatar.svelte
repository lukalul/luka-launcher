<script lang="ts">
  import { face, skinOf } from "../lib/skin";

  // Microsoft accounts show their real skin's face and hat layer; offline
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

  const pixels = $derived(face(seed));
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

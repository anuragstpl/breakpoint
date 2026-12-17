<script lang="ts">
  // Waveform ring: bars round a glass disc that bounce with your voice; while working an arc runs round
  // the ring; muted, the ring lies flat and red.
  import { colors, busy, hearing } from "./palette";
  let { state = "listening", level = 0, size = 56 }: { state?: string; level?: number; size?: number } = $props();

  const N = 28;
  const k = $derived(colors(state));
  // How far the bars reach: a gentle idle sway, up to full length with a loud voice.
  const hi = $derived(hearing(state) ? Math.min(1, 0.38 + Math.min(level, 1) * 0.9 + (state === "speaking" ? 0.15 : 0)) : 0.22);
  const dur = $derived(state === "speaking" ? 0.26 : 0.9);
  const bars = Array.from({ length: N }, (_, i) => ({ rot: (360 / N) * i, delay: -((i * 137) % 90) / 100 }));
</script>

<div class="wave" class:still={!hearing(state)} style="--s:{size}px; --c:{k.c}; --glow:{k.glow}; --hi:{hi}; --dur:{dur}s">
  <div class="glow"></div>
  {#each bars as b}
    <div class="bar" style="transform: rotate({b.rot}deg)"><i style="animation-delay: {b.delay}s"></i></div>
  {/each}
  {#if busy(state)}
    <svg class="arc" viewBox="0 0 100 100" aria-hidden="true"><circle cx="50" cy="50" r="36" /></svg>
  {/if}
  <div class="disc">
    <svg viewBox="0 0 24 24" aria-hidden="true">
      {#if state === "muted" || state === "off"}
        <path d="M3 3l18 18M9 9v3a3 3 0 0 0 5 2.2M15 10V5a3 3 0 0 0-5.9-.8M19 11a7 7 0 0 1-1.2 3.9M5 11a7 7 0 0 0 11.3 5.5M12 18v3" />
      {:else}
        <rect x="9" y="3" width="6" height="11" rx="3" /><path d="M5 11a7 7 0 0 0 14 0M12 18v3" />
      {/if}
    </svg>
  </div>
</div>

<style>
  .wave {
    position: relative;
    width: var(--s);
    height: var(--s);
  }
  .glow {
    position: absolute;
    inset: -18%;
    border-radius: 50%;
    background: radial-gradient(circle, var(--glow) 0%, transparent 62%);
    animation: breathe 2.6s ease-in-out infinite;
  }
  .bar {
    position: absolute;
    left: calc(50% - var(--s) * 0.022);
    top: 0;
    width: calc(var(--s) * 0.044);
    height: calc(var(--s) * 0.2);
    transform-origin: 50% calc(var(--s) * 0.5);
  }
  .bar i {
    display: block;
    width: 100%;
    height: 100%;
    border-radius: 9px;
    background: var(--c);
    box-shadow: 0 0 4px var(--glow);
    transform-origin: 50% 100%;
    animation: wv var(--dur) ease-in-out infinite alternate;
  }
  .still .bar i {
    animation: none;
    transform: scaleY(0.22);
  }
  .arc {
    position: absolute;
    inset: 0;
    animation: spin 1.3s linear infinite;
  }
  .arc circle {
    fill: none;
    stroke: var(--c);
    stroke-width: 5;
    stroke-linecap: round;
    stroke-dasharray: 60 200;
  }
  .disc {
    position: absolute;
    inset: 22%;
    border-radius: 50%;
    background: radial-gradient(circle at 35% 30%, #2d3444, #0e1118);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.14), 0 0 10px var(--glow);
    display: grid;
    place-items: center;
  }
  .disc svg {
    width: 46%;
    height: 46%;
    fill: none;
    stroke: var(--c);
    stroke-width: 2.2;
    stroke-linecap: round;
  }
  @keyframes wv {
    from { transform: scaleY(0.22); }
    to { transform: scaleY(var(--hi)); }
  }
  @keyframes spin {
    to { transform: rotate(360deg); }
  }
  @keyframes breathe {
    0%, 100% { opacity: 0.45; }
    50% { opacity: 1; }
  }
  @media (prefers-reduced-motion: reduce) {
    .glow, .bar i, .arc { animation: none; }
  }
</style>

<script lang="ts">
  // Status rings: a glowing core in two rings. While working the outer ring fills one segment per step
  // and the core shows what it is doing (clicking, typing, looking); otherwise a mic.
  import { colors, busy, hearing, actionOf } from "./palette";
  let {
    state = "listening",
    level = 0,
    size = 56,
    step = 0,
    action = "",
  }: { state?: string; level?: number; size?: number; step?: number; action?: string } = $props();

  const k = $derived(colors(state));
  const C = 2 * Math.PI * 44;
  // A full ring while listening, empty when muted, and step N of each ten while working.
  const frac = $derived(busy(state) ? (((Math.max(step, 1) - 1) % 10) + 1) / 10 : hearing(state) ? 1 : 0);
  const core = $derived(1 + (hearing(state) ? Math.min(level, 1) * 0.16 : 0));
  const icon = $derived(state === "muted" || state === "off" ? "muted" : busy(state) ? actionOf(action) : "mic");
</script>

<div class="rings" class:still={state === "muted" || state === "off"} style="--s:{size}px; --c:{k.c}; --c2:{k.c2}; --glow:{k.glow}; --k:{core}">
  <svg class="dots" viewBox="0 0 100 100" aria-hidden="true"><circle cx="50" cy="50" r="48" /></svg>
  <svg class="progress" viewBox="0 0 100 100" aria-hidden="true">
    <circle class="track" cx="50" cy="50" r="44" />
    <circle class="fill" cx="50" cy="50" r="44" style="stroke-dasharray: {C * frac} {C}" />
  </svg>
  <svg class="inner" viewBox="0 0 100 100" aria-hidden="true"><circle cx="50" cy="50" r="34" /></svg>
  <div class="core">
    <svg viewBox="0 0 24 24" aria-hidden="true">
      {#if icon === "click"}
        <path d="M5 3l12 6-5 2-2 5z" /><path d="M12 11l6 6" />
      {:else if icon === "type"}
        <rect x="3" y="7" width="18" height="11" rx="2" /><path d="M7 11h.01M11 11h.01M15 11h.01M8 15h8" />
      {:else if icon === "look"}
        <path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z" /><circle cx="12" cy="12" r="3" />
      {:else if icon === "other"}
        <path d="M12 3v4M12 17v4M3 12h4M17 12h4M6 6l2.5 2.5M15.5 15.5L18 18M6 18l2.5-2.5M15.5 8.5L18 6" />
      {:else if icon === "muted"}
        <path d="M3 3l18 18M9 9v3a3 3 0 0 0 5 2.2M15 10V5a3 3 0 0 0-5.9-.8M19 11a7 7 0 0 1-1.2 3.9M5 11a7 7 0 0 0 11.3 5.5M12 18v3" />
      {:else}
        <rect x="9" y="3" width="6" height="11" rx="3" /><path d="M5 11a7 7 0 0 0 14 0M12 18v3" />
      {/if}
    </svg>
  </div>
</div>

<style>
  .rings {
    position: relative;
    width: var(--s);
    height: var(--s);
    display: grid;
    place-items: center;
  }
  svg.dots,
  svg.progress,
  svg.inner {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    fill: none;
  }
  .dots circle {
    stroke: var(--c);
    stroke-opacity: 0.4;
    stroke-width: 2;
    stroke-dasharray: 1.5 6;
  }
  .dots {
    animation: spin 9s linear infinite;
  }
  .progress {
    transform: rotate(-90deg);
  }
  .track {
    stroke: rgba(120, 130, 150, 0.25);
    stroke-width: 6;
  }
  .fill {
    stroke: var(--c);
    stroke-width: 6;
    stroke-linecap: round;
    transition: stroke-dasharray 0.4s ease;
    filter: drop-shadow(0 0 3px var(--glow));
  }
  .inner circle {
    stroke: var(--c);
    stroke-opacity: 0.6;
    stroke-width: 2;
    stroke-dasharray: 9 7;
  }
  .inner {
    animation: spin 6s linear infinite reverse;
  }
  .core {
    position: relative;
    width: 54%;
    height: 54%;
    border-radius: 50%;
    background: radial-gradient(circle at 38% 32%, #ffffff, var(--c) 45%, var(--c2));
    box-shadow: 0 0 14px var(--glow);
    display: grid;
    place-items: center;
    transform: scale(var(--k));
    transition: transform 0.09s linear;
    animation: breathe 2.6s ease-in-out infinite;
  }
  .core svg {
    width: 52%;
    height: 52%;
    fill: none;
    stroke: #0b0d12;
    stroke-width: 2.3;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .still .dots,
  .still .inner,
  .still .core {
    animation: none;
  }
  @keyframes spin {
    to { transform: rotate(360deg); }
  }
  @keyframes breathe {
    0%, 100% { filter: brightness(0.92); }
    50% { filter: brightness(1.15); }
  }
  @media (prefers-reduced-motion: reduce) {
    .dots, .inner, .core { animation: none; }
  }
</style>

<script lang="ts">
  // Liquid drop: a glossy drop of light that wobbles and swells with your voice, churns while working
  // and settles into a still round bead when muted.
  import { colors, busy } from "./palette";
  let { state = "listening", level = 0, size = 56 }: { state?: string; level?: number; size?: number } = $props();
  const k = $derived(colors(state));
  const still = $derived(state === "muted" || state === "off");
  const swell = $derived(1 + Math.min(level, 1) * 0.18);
  const speed = $derived(state === "speaking" ? 1.1 : busy(state) ? 2 : 6);
</script>

<div class="liquid" class:still class:busy={busy(state)} style="--s:{size}px; --c:{k.c}; --c2:{k.c2}; --glow:{k.glow}; --w:{swell}; --sp:{speed}s">
  <div class="glow"></div>
  <div class="drop"></div>
  <div class="shine"></div>
</div>

<style>
  .liquid {
    position: relative;
    width: var(--s);
    height: var(--s);
    display: grid;
    place-items: center;
  }
  .glow {
    position: absolute;
    inset: -20%;
    border-radius: 50%;
    background: radial-gradient(circle, var(--glow) 0%, transparent 62%);
    animation: breathe 2.6s ease-in-out infinite;
  }
  .drop {
    position: absolute;
    inset: 12%;
    background: radial-gradient(circle at 34% 28%, #ffffff 0%, var(--c) 32%, var(--c2) 88%);
    box-shadow: inset -5px -7px 12px rgba(0, 0, 0, 0.45), inset 4px 4px 9px rgba(255, 255, 255, 0.35), 0 0 14px var(--glow);
    transform: scale(var(--w));
    transition: transform 0.1s linear;
    animation: blob var(--sp) ease-in-out infinite;
  }
  .busy .drop {
    animation: blob var(--sp) ease-in-out infinite, spin 3s linear infinite;
  }
  .shine {
    position: absolute;
    left: 28%;
    top: 22%;
    width: 22%;
    height: 13%;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.75);
    filter: blur(1.5px);
    transform: rotate(-25deg);
  }
  .still .drop {
    animation: none;
    border-radius: 50%;
  }
  .still .glow {
    animation-duration: 4s;
  }
  @keyframes blob {
    0%, 100% { border-radius: 58% 42% 55% 45% / 48% 60% 40% 52%; }
    33% { border-radius: 42% 58% 38% 62% / 60% 40% 58% 42%; }
    66% { border-radius: 50% 50% 62% 38% / 38% 55% 45% 62%; }
  }
  @keyframes spin {
    to { rotate: 360deg; }
  }
  @keyframes breathe {
    0%, 100% { opacity: 0.45; }
    50% { opacity: 1; }
  }
  @media (prefers-reduced-motion: reduce) {
    .glow, .drop { animation: none; border-radius: 50%; }
  }
</style>

<script lang="ts">
  // Living eye: looks about and blinks while listening, its pupil widening with your voice; darts about
  // while working; shut when muted.
  import { colors, busy } from "./palette";
  let { state = "listening", level = 0, size = 56 }: { state?: string; level?: number; size?: number } = $props();
  const k = $derived(colors(state));
  const shut = $derived(state === "muted" || state === "off");
  const pupil = $derived(1 + (state === "speaking" ? 0.25 : 0) + Math.min(level, 1) * 0.35);
</script>

<div class="eye" class:shut class:busy={busy(state)} style="--s:{size}px; --c:{k.c}; --c2:{k.c2}; --glow:{k.glow}; --pu:{pupil}">
  <div class="glow"></div>
  <div class="ball">
    <div class="iris"><div class="pupil"><span></span></div></div>
    <div class="lid top"></div>
    <div class="lid bottom"></div>
  </div>
</div>

<style>
  .eye {
    position: relative;
    width: var(--s);
    height: var(--s);
    display: grid;
    place-items: center;
  }
  .glow {
    position: absolute;
    inset: -18%;
    border-radius: 50%;
    background: radial-gradient(circle, var(--glow) 0%, transparent 62%);
    animation: breathe 2.8s ease-in-out infinite;
  }
  .ball {
    position: relative;
    width: 88%;
    height: 88%;
    border-radius: 50%;
    overflow: hidden;
    background: radial-gradient(circle at 40% 35%, #f6f8fa, #bcc3cc 80%, #7f8792);
    box-shadow: 0 0 0 2px #0b0d12, 0 0 0 3.5px var(--c);
  }
  .iris {
    position: absolute;
    inset: 28%;
    border-radius: 50%;
    background: radial-gradient(circle at 40% 35%, var(--c), var(--c2) 78%);
    display: grid;
    place-items: center;
    animation: look 5s ease-in-out infinite;
  }
  .busy .iris {
    animation: dart 1.4s ease-in-out infinite;
  }
  .pupil {
    position: relative;
    width: 40%;
    height: 40%;
    border-radius: 50%;
    background: #05070a;
    transform: scale(var(--pu));
    transition: transform 0.1s linear;
  }
  .pupil span {
    position: absolute;
    left: 14%;
    top: 14%;
    width: 32%;
    height: 32%;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.85);
  }
  .lid {
    position: absolute;
    left: 0;
    width: 100%;
    height: 51%;
    background: #1c2130;
    transform: scaleY(0);
    animation: blink 4.6s infinite;
  }
  .top { top: 0; transform-origin: 50% 0; }
  .bottom { bottom: 0; transform-origin: 50% 100%; }
  .shut .lid {
    animation: none;
    transform: scaleY(1);
  }
  .shut .glow {
    animation-duration: 4s;
  }
  @keyframes look {
    0%, 18% { transform: translate(0, 0); }
    25%, 45% { transform: translate(-18%, -6%); }
    52%, 72% { transform: translate(16%, 8%); }
    80%, 100% { transform: translate(0, 0); }
  }
  @keyframes dart {
    0%, 40% { transform: translate(20%, 14%); }
    50%, 90% { transform: translate(-14%, 16%); }
    100% { transform: translate(20%, 14%); }
  }
  @keyframes blink {
    0%, 46%, 54%, 100% { transform: scaleY(0); }
    50% { transform: scaleY(1); }
  }
  @keyframes breathe {
    0%, 100% { opacity: 0.45; }
    50% { opacity: 1; }
  }
  @media (prefers-reduced-motion: reduce) {
    .glow, .iris, .lid { animation: none; }
  }
</style>

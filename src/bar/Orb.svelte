<script lang="ts">
  let { state = "listening", level = 0, size = 32 }: { state?: string; level?: number; size?: number } = $props();
  const scale = $derived(state === "listening" || state === "speaking" ? 1 + Math.min(level, 1) * 0.35 : 1);
</script>

<div class="orb {state}" style="--s:{size}px; --k:{scale}">
  <div class="halo"></div>
  <div class="core"></div>
  {#if state === "working" || state === "thinking" || state === "review"}
    <div class="ring"></div>
  {/if}
</div>

<style>
  .orb {
    /* Listening: green; muted: red (below). */
    --c: #22c55e;
    --c2: #15803d;
    position: relative;
    width: var(--s);
    height: var(--s);
    flex: none;
    display: grid;
    place-items: center;
  }
  .core {
    width: 62%;
    height: 62%;
    border-radius: 50%;
    background: radial-gradient(circle at 35% 30%, #fff 0%, color-mix(in srgb, var(--c) 60%, #fff) 18%, var(--c) 55%, var(--c2) 100%);
    transform: scale(var(--k));
    transition: transform 0.08s linear, background 0.3s, filter 0.3s;
    box-shadow: 0 0 14px color-mix(in srgb, var(--c) 70%, transparent);
  }
  .halo {
    position: absolute;
    inset: 0;
    border-radius: 50%;
    background: radial-gradient(circle, color-mix(in srgb, var(--c) 40%, transparent) 0%, transparent 70%);
    transform: scale(var(--k));
    transition: transform 0.08s linear;
  }
  .listening .halo {
    animation: breathe 2.6s ease-in-out infinite;
  }
  .speaking .core {
    filter: saturate(1.4) brightness(1.1);
  }
  .working .core,
  .thinking .core {
    background: radial-gradient(circle at 35% 30%, #fff 0%, #fde68a 18%, #f59e0b 60%, #ec4899 100%);
    box-shadow: 0 0 14px rgba(245, 158, 11, 0.7);
  }
  .review .core {
    background: radial-gradient(circle at 35% 30%, #fff 0%, #fde68a 20%, #f59e0b 100%);
  }
  .orb.muted {
    --c: #ef4444;
    --c2: #991b1b;
  }
  .muted .core {
    background: radial-gradient(circle at 35% 30%, #fff 0%, #fca5a5 18%, #ef4444 55%, #991b1b 100%);
    box-shadow: 0 0 12px rgba(239, 68, 68, 0.6);
  }
  .off .core {
    background: radial-gradient(circle at 35% 30%, #ddd 0%, #8a8aa0 60%, #55556b 100%);
    box-shadow: none;
  }
  .off .halo {
    display: none;
  }
  .ring {
    position: absolute;
    inset: 0;
    border-radius: 50%;
    border: 2px solid transparent;
    border-top-color: #f59e0b;
    border-right-color: var(--c2);
    animation: spin 0.9s linear infinite;
  }
  .review .ring {
    animation-duration: 2s;
  }
  @keyframes breathe {
    0%,
    100% {
      opacity: 0.55;
    }
    50% {
      opacity: 1;
    }
  }
</style>

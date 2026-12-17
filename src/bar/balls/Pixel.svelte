<script lang="ts">
  // Pixel buddy: a tiny LED face. Smiles while listening, talks back as you speak (its mouth opens with
  // your voice), focuses while working, sleeps when muted.
  import { colors, busy } from "./palette";
  let { state = "listening", level = 0, size = 56 }: { state?: string; level?: number; size?: number } = $props();
  const k = $derived(colors(state));

  const FACES: Record<string, string[]> = {
    smile: ["...........", "...........", "..ee...ee..", "..ee...ee..", "...........", "...........", "..m.....m..", "...mmmmm...", "...........", "...........", "..........."],
    open: ["...........", "...........", "..ee...ee..", "..ee...ee..", "...........", "....mmm....", "...m...m...", "...m...m...", "....mmm....", "...........", "..........."],
    half: ["...........", "...........", "..ee...ee..", "..ee...ee..", "...........", "...........", "....mmm....", "...m...m...", "....mmm....", "...........", "..........."],
    focus: ["...........", "...........", "...ee...ee.", "...ee...ee.", "...........", "...........", "...........", "...mmmmm...", "...........", "..........x", ".........xx"],
    sleep: ["...........", "...........", "...........", "..eee.eee..", "...........", "...........", "...........", "....mmm....", "........z..", ".........zz", "..........."],
  };
  const face = $derived(
    state === "muted" || state === "off" ? "sleep" : busy(state) ? "focus" : state === "speaking" ? (level > 0.45 ? "open" : "half") : "smile",
  );
  const cells = $derived(FACES[face].join("").split(""));
</script>

<div class="pixel" class:asleep={face === "sleep"} style="--s:{size}px; --c:{k.c}; --glow:{k.glow}">
  <div class="glow"></div>
  <div class="screen">
    {#each cells as ch}
      <i class:on={ch !== "."} class:eye={ch === "e"}></i>
    {/each}
  </div>
</div>

<style>
  .pixel {
    position: relative;
    width: var(--s);
    height: var(--s);
    display: grid;
    place-items: center;
  }
  .glow {
    position: absolute;
    inset: -16%;
    border-radius: 50%;
    background: radial-gradient(circle, var(--glow) 0%, transparent 62%);
    animation: breathe 2.8s ease-in-out infinite;
  }
  .screen {
    position: relative;
    width: 94%;
    height: 94%;
    box-sizing: border-box;
    padding: 7%;
    border-radius: 26%;
    background: #10131a;
    border: 1.5px solid #2a3040;
    display: grid;
    grid-template-columns: repeat(11, minmax(0, 1fr));
    grid-template-rows: repeat(11, minmax(0, 1fr));
    gap: 1px;
  }
  i {
    display: block;
    border-radius: 1px;
    background: #181c26;
  }
  i.on {
    background: var(--c);
    box-shadow: 0 0 4px var(--c);
  }
  i.eye {
    animation: blink 4s infinite;
  }
  .asleep i.eye {
    animation: none;
  }
  .asleep .glow {
    animation-duration: 4s;
  }
  @keyframes blink {
    0%, 44%, 52%, 100% { opacity: 1; }
    48% { opacity: 0.1; }
  }
  @keyframes breathe {
    0%, 100% { opacity: 0.45; }
    50% { opacity: 1; }
  }
  @media (prefers-reduced-motion: reduce) {
    .glow, i.eye { animation: none; }
  }
</style>

<script lang="ts">
  // The bar folded down: a small living globe drawn in glowing dots. It turns slowly while Breakpoint
  // listens, ripples with your voice, spins up with a satellite in orbit while it works, glows red when
  // the microphone is muted and goes still and grey when there is no microphone.
  import { onMount } from "svelte";
  import { isLand } from "./land";

  let { state = "listening", level = 0, size = 56 }: { state?: string; level?: number; size?: number } = $props();

  type Look = { dot: string; sea: string; core: string; edge: string; glow: string; spin: number };
  const LOOKS: Record<string, Look> = {
    listening: { dot: "#4ade80", sea: "#16a34a", core: "#03200f", edge: "#22c55e", glow: "rgba(34,197,94,0.55)", spin: 0.35 },
    speaking: { dot: "#86efac", sea: "#22c55e", core: "#042a14", edge: "#4ade80", glow: "rgba(74,222,128,0.75)", spin: 0.5 },
    working: { dot: "#fcd34d", sea: "#d97706", core: "#2a1503", edge: "#f59e0b", glow: "rgba(251,146,60,0.7)", spin: 1.1 },
    thinking: { dot: "#fcd34d", sea: "#d97706", core: "#2a1503", edge: "#f59e0b", glow: "rgba(251,146,60,0.7)", spin: 0.8 },
    review: { dot: "#fde047", sea: "#ca8a04", core: "#271d02", edge: "#facc15", glow: "rgba(250,204,21,0.7)", spin: 0.25 },
    muted: { dot: "#fca5a5", sea: "#dc2626", core: "#2a0707", edge: "#ef4444", glow: "rgba(239,68,68,0.55)", spin: 0.12 },
    off: { dot: "#a1a1aa", sea: "#52525b", core: "#18181b", edge: "#71717a", glow: "rgba(0,0,0,0)", spin: 0 },
  };
  const look = $derived(LOOKS[state] ?? LOOKS.listening);
  const orbiting = $derived(state === "working" || state === "thinking" || state === "review");

  // Points spread evenly over the sphere (a Fibonacci lattice); land ones draw bright, sea ones faint.
  type P = { x: number; y: number; z: number; land: boolean };
  const POINTS: P[] = (() => {
    const n = 1500;
    const golden = Math.PI * (3 - Math.sqrt(5));
    const out: P[] = [];
    for (let i = 0; i < n; i++) {
      const y = 1 - (i / (n - 1)) * 2;
      const r = Math.sqrt(1 - y * y);
      const t = golden * i;
      const x = Math.cos(t) * r;
      const z = Math.sin(t) * r;
      const lat = (Math.asin(y) * 180) / Math.PI;
      const lon = (Math.atan2(z, x) * 180) / Math.PI;
      const land = isLand(lat, lon);
      if (land || i % 3 === 0) out.push({ x, y, z, land });
    }
    return out;
  })();

  const PAD = 1.5;
  let canvas: HTMLCanvasElement;
  let lv = 0; // smoothed voice level

  onMount(() => {
    const ctx = canvas.getContext("2d")!;
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    let raf = 0;
    let last = performance.now();
    let drawn = 0;
    let angle = 2.2; // start with Africa and Asia facing
    const tilt = 0.38;
    const trail: { x: number; y: number }[] = [];

    const frame = (now: number) => {
      raf = requestAnimationFrame(frame);
      if (document.hidden || now - drawn < 33) return; // ~30 fps is plenty, and kinder to the CPU
      drawn = now;
      const dt = Math.min(0.1, (now - last) / 1000);
      last = now;
      const L = look;
      lv += ((state === "listening" || state === "speaking" ? level : 0) - lv) * 0.25;
      if (!reduce) angle += dt * L.spin;

      const dpr = window.devicePixelRatio || 1;
      const px = Math.round(size * PAD * dpr); // room around the planet for the satellite's orbit
      if (canvas.width !== px) {
        canvas.width = px;
        canvas.height = px;
      }
      const R = size * dpr * 0.42;
      const cx = px / 2;
      const cy = px / 2;
      ctx.clearRect(0, 0, px, px);

      const t = now / 1000;
      const sat = orbiting && !reduce ? satellite(t, R, cx, cy) : null;
      if (sat && sat.z < 0) drawSat(ctx, sat, trail, L, dpr, false);

      // The dark body of the planet, lit from the top left.
      const body = ctx.createRadialGradient(cx - R * 0.35, cy - R * 0.4, R * 0.1, cx, cy, R * 1.02);
      body.addColorStop(0, mix(L.core, "#ffffff", 0.14));
      body.addColorStop(0.7, L.core);
      body.addColorStop(1, "#000000");
      ctx.fillStyle = body;
      ctx.beginPath();
      ctx.arc(cx, cy, R, 0, Math.PI * 2);
      ctx.fill();

      // The dots, turned and tilted, rippling outward from the middle with your voice.
      const ca = Math.cos(angle), sa = Math.sin(angle), ct = Math.cos(tilt), st = Math.sin(tilt);
      const amp = reduce ? 0 : Math.min(lv, 1) * 0.11;
      for (const p of POINTS) {
        const x1 = p.x * ca - p.z * sa;
        const z1 = p.x * sa + p.z * ca;
        const y2 = p.y * ct - z1 * st;
        const z2 = p.y * st + z1 * ct;
        if (z2 < -0.05) continue; // the far side
        const d = Math.acos(Math.min(1, z2)); // distance from the middle of the visible face
        const k = 1 + amp * Math.max(0, Math.sin(d * 7 - t * 9));
        const sx = cx + x1 * R * k;
        const sy = cy - y2 * R * k;
        const shade = 0.45 + 0.55 * Math.max(0, z2);
        ctx.globalAlpha = p.land ? shade : shade * 0.3;
        ctx.fillStyle = p.land ? (k > 1.02 ? "#ffffff" : L.dot) : L.sea;
        const s = (p.land ? 1.6 : 0.8) * dpr * (0.65 + 0.35 * z2) * (size / 56);
        ctx.fillRect(sx - s / 2, sy - s / 2, s, s);
      }
      ctx.globalAlpha = 1;

      // Atmosphere: a thin glowing rim.
      const rim = ctx.createRadialGradient(cx, cy, R * 0.86, cx, cy, R * 1.12);
      rim.addColorStop(0, "rgba(0,0,0,0)");
      rim.addColorStop(0.55, hexA(L.edge, 0.55 + lv * 0.4));
      rim.addColorStop(1, "rgba(0,0,0,0)");
      ctx.fillStyle = rim;
      ctx.beginPath();
      ctx.arc(cx, cy, R * 1.12, 0, Math.PI * 2);
      ctx.fill();

      // A soft reflection, so it reads as glass over the planet.
      const spec = ctx.createRadialGradient(cx - R * 0.42, cy - R * 0.48, 0, cx - R * 0.42, cy - R * 0.48, R * 0.6);
      spec.addColorStop(0, "rgba(255,255,255,0.32)");
      spec.addColorStop(1, "rgba(255,255,255,0)");
      ctx.fillStyle = spec;
      ctx.beginPath();
      ctx.arc(cx, cy, R, 0, Math.PI * 2);
      ctx.fill();

      if (sat && sat.z >= 0) drawSat(ctx, sat, trail, L, dpr, true);
      if (!sat) trail.length = 0;
    };
    raf = requestAnimationFrame(frame);
    return () => cancelAnimationFrame(raf);
  });

  /** A satellite on a tilted orbit while Breakpoint works. */
  function satellite(t: number, R: number, cx: number, cy: number) {
    const a = t * 2.4;
    const ox = Math.cos(a) * R * 1.32;
    const oy = Math.sin(a) * R * 0.42;
    const tilt = -0.42;
    return { x: cx + ox * Math.cos(tilt) - oy * Math.sin(tilt), y: cy + ox * Math.sin(tilt) + oy * Math.cos(tilt), z: Math.sin(a) };
  }

  function drawSat(ctx: CanvasRenderingContext2D, s: { x: number; y: number; z: number }, trail: { x: number; y: number }[], L: Look, dpr: number, front: boolean) {
    trail.push({ x: s.x, y: s.y });
    if (trail.length > 9) trail.shift();
    trail.forEach((p, i) => {
      ctx.globalAlpha = ((i + 1) / trail.length) * (front ? 0.5 : 0.2);
      ctx.fillStyle = L.dot;
      ctx.beginPath();
      ctx.arc(p.x, p.y, 1.1 * dpr, 0, Math.PI * 2);
      ctx.fill();
    });
    ctx.globalAlpha = front ? 1 : 0.35;
    ctx.fillStyle = "#ffffff";
    ctx.shadowColor = L.edge;
    ctx.shadowBlur = 6 * dpr;
    ctx.beginPath();
    ctx.arc(s.x, s.y, 2 * dpr, 0, Math.PI * 2);
    ctx.fill();
    ctx.shadowBlur = 0;
    ctx.globalAlpha = 1;
  }

  function mix(a: string, b: string, f: number): string {
    const pa = parseInt(a.slice(1), 16), pb = parseInt(b.slice(1), 16);
    const ch = (s: number) => Math.round(((pa >> s) & 255) * (1 - f) + ((pb >> s) & 255) * f);
    return `rgb(${ch(16)},${ch(8)},${ch(0)})`;
  }
  function hexA(h: string, a: number): string {
    const v = parseInt(h.slice(1), 16);
    return `rgba(${(v >> 16) & 255},${(v >> 8) & 255},${v & 255},${Math.min(1, a)})`;
  }
</script>

<div class="ball {state}" style="--s:{size}px; --glow:{look.glow}; --p:{1 + Math.min(level, 1) * 0.15}">
  <div class="glow"></div>
  <canvas bind:this={canvas} style="width:{size * PAD}px; height:{size * PAD}px; margin:{(-size * (PAD - 1)) / 2}px"></canvas>
</div>

<style>
  .ball {
    position: relative;
    width: var(--s);
    height: var(--s);
    display: grid;
    place-items: center;
  }
  .glow {
    position: absolute;
    inset: -22%;
    border-radius: 50%;
    background: radial-gradient(circle, var(--glow) 0%, transparent 62%);
    animation: breathe 2.8s ease-in-out infinite;
    pointer-events: none;
  }
  .speaking .glow {
    transform: scale(var(--p));
    transition: transform 0.09s linear;
  }
  .working .glow,
  .thinking .glow {
    animation-duration: 1.2s;
  }
  .muted .glow {
    animation-duration: 4s;
  }
  .off .glow {
    display: none;
  }
  canvas {
    position: relative;
    display: block;
    pointer-events: none;
  }
  @keyframes breathe {
    0%, 100% { opacity: 0.45; }
    50% { opacity: 1; }
  }
  @media (prefers-reduced-motion: reduce) {
    .glow { animation: none; }
  }
</style>

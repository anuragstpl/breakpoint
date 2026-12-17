<script lang="ts">
  import { onMount } from "svelte";
  import { api, on, onAgent, applyTheme, type Config } from "../lib/ipc";

  type Shape = { id: number; shape: string; x: number; y: number; w?: number; h?: number; x2?: number; y2?: number; text?: string; color: string };
  type Pulse = { id: number; x: number; y: number };

  let shapes = $state<Shape[]>([]);
  let pulses = $state<Pulse[]>([]);
  let pointer = $state<{ x: number; y: number; label: string; review: boolean } | null>(null);
  let caption = $state<{ text: string; id: number } | null>(null);
  let capStyle = $state<{ background: string; color: string; size: number }>({ background: "rgba(16,16,28,.88)", color: "#fff", size: 18 });
  let running = $state(false);
  let fading = $state(false);
  let accent = $state("#7c5cff");
  let nextId = 1;
  let captionTimer: ReturnType<typeof setTimeout> | undefined;

  function color(c?: string) {
    return c && c.trim() ? c : accent;
  }

  function arrowHead(s: Shape) {
    const x2 = s.x2 ?? s.x + 80, y2 = s.y2 ?? s.y;
    const a = Math.atan2(y2 - s.y, x2 - s.x);
    const l = 16;
    const p1 = [x2 - l * Math.cos(a - 0.45), y2 - l * Math.sin(a - 0.45)];
    const p2 = [x2 - l * Math.cos(a + 0.45), y2 - l * Math.sin(a + 0.45)];
    return `M${p1[0]},${p1[1]} L${x2},${y2} L${p2[0]},${p2[1]}`;
  }

  /** A slightly wobbly ellipse, like a hand-drawn circle. */
  function wobble(cx: number, cy: number, rx: number, ry: number) {
    const pts: string[] = [];
    const n = 36;
    for (let i = 0; i <= n + 3; i++) {
      const t = (i / n) * Math.PI * 2 - 0.6;
      const j = 1 + Math.sin(i * 1.7) * 0.025 + (i > n ? 0.06 : 0);
      pts.push(`${(cx + Math.cos(t) * rx * j).toFixed(1)},${(cy + Math.sin(t) * ry * j).toFixed(1)}`);
    }
    return "M" + pts.join(" L");
  }

  function handle(cmd: any) {
    fading = false;
    switch (cmd.op) {
      case "point":
        pointer = { x: cmd.x, y: cmd.y, label: cmd.label ?? "", review: !!cmd.review };
        break;
      case "clear_review":
        if (pointer?.review) pointer = null;
        break;
      case "annotate":
        shapes = [...shapes.slice(-30), { id: nextId++, shape: cmd.shape || "circle", x: cmd.x, y: cmd.y, w: cmd.w, h: cmd.h, x2: cmd.x2, y2: cmd.y2, text: cmd.text, color: color(cmd.color) }];
        break;
      case "pulse": {
        const p = { id: nextId++, x: cmd.x, y: cmd.y };
        pulses = [...pulses, p];
        setTimeout(() => (pulses = pulses.filter((q) => q.id !== p.id)), 900);
        break;
      }
      case "cursor": {
        const p = { id: nextId++, x: cmd.x, y: cmd.y };
        pulses = [...pulses, p];
        setTimeout(() => (pulses = pulses.filter((q) => q.id !== p.id)), 900);
        break;
      }
      case "say":
        caption = { text: cmd.text, id: nextId++ };
        clearTimeout(captionTimer);
        captionTimer = setTimeout(() => (caption = null), Math.min(4000 + cmd.text.length * 60, 15000));
        break;
      case "style":
        capStyle = {
          background: cmd.background ?? capStyle.background,
          color: cmd.color ?? capStyle.color,
          size: Math.min(Math.max(Number(cmd.size) || capStyle.size, 12), 48),
        };
        break;
      case "clear":
        shapes = [];
        pointer = null;
        caption = null;
        break;
      case "fade":
        fading = true;
        setTimeout(() => {
          if (fading) {
            shapes = [];
            pointer = null;
            caption = null;
            fading = false;
          }
        }, 700);
        break;
    }
  }

  onMount(() => {
    api.state().then((s) => {
      const c: Config = s.config;
      applyTheme(c);
      accent = c.accent || accent;
      capStyle = { ...capStyle, background: c.caption_background || capStyle.background, color: c.caption_color || capStyle.color };
    });
    const u = [
      on<any>("overlay", handle),
      onAgent(({ kind, data }) => {
        if (kind === "running") running = data;
      }),
      on<Config>("config", (c) => {
        applyTheme(c);
        accent = c.accent;
        capStyle = { ...capStyle, background: c.caption_background, color: c.caption_color };
      }),
    ];
    return () => u.forEach((p) => p.then((f) => f()));
  });
</script>

<div class="screen" class:fading>
  <div class="edge" class:on={running}></div>

  <svg class="draw" width="100%" height="100%">
    {#each shapes as s (s.id)}
      {#if s.shape === "circle"}
        <path class="stroke" d={wobble(s.x, s.y, (s.w ?? 120) / 2 + 8, (s.h ?? s.w ?? 120) / 2 + 8)} stroke={s.color} />
      {:else if s.shape === "box"}
        <rect class="stroke" x={s.x - (s.w ?? 160) / 2 - 6} y={s.y - (s.h ?? 60) / 2 - 6} width={(s.w ?? 160) + 12} height={(s.h ?? 60) + 12} rx="12" stroke={s.color} />
      {:else if s.shape === "arrow"}
        <path class="stroke" d={`M${s.x},${s.y} Q${(s.x + (s.x2 ?? s.x + 80)) / 2 + 20},${(s.y + (s.y2 ?? s.y)) / 2 - 30} ${s.x2 ?? s.x + 80},${s.y2 ?? s.y}`} stroke={s.color} />
        <path class="stroke head" d={arrowHead(s)} stroke={s.color} />
      {:else if s.shape === "underline"}
        <path class="stroke" d={`M${s.x - (s.w ?? 140) / 2},${s.y + 4} q${(s.w ?? 140) / 4},6 ${(s.w ?? 140) / 2},0 t${(s.w ?? 140) / 2},0`} stroke={s.color} />
      {/if}
    {/each}
  </svg>

  {#each shapes as s (s.id)}
    {#if s.text}
      <div
        class="label"
        style="left:{s.shape === 'arrow' ? s.x : s.x}px; top:{s.shape === 'circle' || s.shape === 'box' ? s.y + (s.h ?? s.w ?? 120) / 2 + 18 : s.y + 14}px; --c:{s.color}"
      >
        {s.text}
      </div>
    {/if}
  {/each}

  {#each pulses as p (p.id)}
    <div class="pulse" style="left:{p.x}px; top:{p.y}px"></div>
  {/each}

  {#if pointer}
    <div class="pointer" class:review={pointer.review} style="left:{pointer.x}px; top:{pointer.y}px">
      <svg viewBox="0 0 32 32" class="arrow"><path d="M4 3l22 10-9.5 3L13 26z" /></svg>
      <div class="ring"></div>
      {#if pointer.label}<div class="plabel">{pointer.label}</div>{/if}
    </div>
  {/if}

  {#if caption}
    {#key caption.id}
      <div class="caption" style="background:{capStyle.background}; color:{capStyle.color}; font-size:{capStyle.size}px">
        {caption.text}
      </div>
    {/key}
  {/if}
</div>

<style>
  .screen {
    position: fixed;
    inset: 0;
    pointer-events: none;
    transition: opacity 0.6s;
  }
  .screen.fading {
    opacity: 0;
  }

  .edge {
    position: absolute;
    inset: 0;
    opacity: 0;
    transition: opacity 0.6s;
    box-shadow:
      inset 0 0 0 2px color-mix(in srgb, var(--accent) 70%, transparent),
      inset 0 0 40px color-mix(in srgb, var(--accent) 35%, transparent),
      inset 0 0 120px color-mix(in srgb, var(--accent-2) 18%, transparent);
  }
  .edge.on {
    opacity: 1;
    animation: glow 2.8s ease-in-out infinite;
  }
  @keyframes glow {
    50% {
      box-shadow:
        inset 0 0 0 2px color-mix(in srgb, var(--accent-2) 70%, transparent),
        inset 0 0 50px color-mix(in srgb, var(--accent-2) 30%, transparent),
        inset 0 0 140px color-mix(in srgb, var(--accent) 20%, transparent);
    }
  }

  .draw {
    position: absolute;
    inset: 0;
    overflow: visible;
  }
  .stroke {
    fill: none;
    stroke-width: 4.5;
    stroke-linecap: round;
    stroke-linejoin: round;
    filter: drop-shadow(0 2px 6px rgba(0, 0, 0, 0.35));
    stroke-dasharray: 2000;
    stroke-dashoffset: 2000;
    animation: draw 0.7s var(--ease) forwards;
  }
  .stroke.head {
    animation-delay: 0.5s;
  }
  @keyframes draw {
    to {
      stroke-dashoffset: 0;
    }
  }

  .label {
    position: absolute;
    transform: translateX(-50%);
    padding: 6px 12px;
    border-radius: 10px;
    background: var(--c);
    color: #fff;
    font-weight: 650;
    font-size: 15px;
    white-space: nowrap;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.35);
    animation: pop 0.35s var(--ease) 0.3s both;
  }

  .pulse {
    position: absolute;
    width: 0;
    height: 0;
  }
  .pulse::before,
  .pulse::after {
    content: "";
    position: absolute;
    left: -22px;
    top: -22px;
    width: 44px;
    height: 44px;
    border-radius: 50%;
    border: 3px solid var(--accent);
    animation: ripple 0.8s var(--ease) forwards;
  }
  .pulse::after {
    animation-delay: 0.15s;
    border-color: var(--accent-2);
  }
  @keyframes ripple {
    from {
      transform: scale(0.3);
      opacity: 1;
    }
    to {
      transform: scale(1.6);
      opacity: 0;
    }
  }

  .pointer {
    position: absolute;
    width: 0;
    height: 0;
    animation: pop 0.35s var(--ease);
  }
  .pointer .arrow {
    position: absolute;
    left: -2px;
    top: -2px;
    width: 40px;
    height: 40px;
    fill: var(--accent);
    stroke: #fff;
    stroke-width: 2;
    stroke-linejoin: round;
    filter: drop-shadow(0 4px 10px rgba(0, 0, 0, 0.45));
    animation: nudge 1.4s ease-in-out infinite;
  }
  .pointer .ring {
    position: absolute;
    left: -26px;
    top: -26px;
    width: 52px;
    height: 52px;
    border-radius: 50%;
    border: 3px solid var(--accent);
    animation: breathe-ring 1.6s ease-in-out infinite;
  }
  .pointer.review .arrow {
    fill: #f59e0b;
  }
  .pointer.review .ring {
    border-color: #f59e0b;
  }
  .plabel {
    position: absolute;
    left: 38px;
    top: 30px;
    padding: 7px 12px;
    border-radius: 10px;
    background: var(--accent);
    color: #fff;
    font-weight: 650;
    font-size: 14.5px;
    white-space: nowrap;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.35);
  }
  .pointer.review .plabel {
    background: #f59e0b;
  }
  @keyframes nudge {
    50% {
      transform: translate(4px, 4px);
    }
  }
  @keyframes breathe-ring {
    50% {
      transform: scale(1.25);
      opacity: 0.4;
    }
  }
  @keyframes pop {
    from {
      transform: scale(0.6);
      opacity: 0;
    }
    to {
      transform: scale(1);
      opacity: 1;
    }
  }

  .caption {
    position: absolute;
    left: 50%;
    bottom: 9vh;
    transform: translateX(-50%);
    max-width: min(70vw, 900px);
    padding: 14px 22px;
    border-radius: 16px;
    font-weight: 600;
    line-height: 1.4;
    text-align: center;
    backdrop-filter: blur(20px);
    box-shadow: 0 16px 50px rgba(0, 0, 0, 0.4);
    border: 1px solid rgba(255, 255, 255, 0.12);
    animation: cap-in 0.35s var(--ease);
  }
  @keyframes cap-in {
    from {
      opacity: 0;
      transform: translate(-50%, 12px);
    }
  }
</style>

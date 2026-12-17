// One set of colours for every ball style: green listening, brighter while you speak, amber working,
// yellow waiting for your OK, red muted, grey with no microphone.

export type Colors = { c: string; c2: string; glow: string; dim: boolean };

const PALETTE: Record<string, Colors> = {
  listening: { c: "#22c55e", c2: "#166534", glow: "rgba(34,197,94,0.5)", dim: false },
  speaking: { c: "#4ade80", c2: "#15803d", glow: "rgba(74,222,128,0.75)", dim: false },
  working: { c: "#f59e0b", c2: "#9a3412", glow: "rgba(251,146,60,0.6)", dim: false },
  thinking: { c: "#f59e0b", c2: "#9a3412", glow: "rgba(251,146,60,0.6)", dim: false },
  review: { c: "#facc15", c2: "#a16207", glow: "rgba(250,204,21,0.6)", dim: false },
  muted: { c: "#ef4444", c2: "#7f1d1d", glow: "rgba(239,68,68,0.45)", dim: false },
  off: { c: "#a1a1aa", c2: "#3f3f46", glow: "rgba(0,0,0,0)", dim: true },
};

export function colors(state: string): Colors {
  return PALETTE[state] ?? PALETTE.listening;
}

export const busy = (state: string) => state === "working" || state === "thinking" || state === "review";
export const hearing = (state: string) => state === "listening" || state === "speaking";

/** What the agent is doing, from its last tool, for styles that show an icon. */
export function actionOf(tool: string | undefined): "click" | "type" | "look" | "other" {
  if (!tool) return "other";
  if (/click|drag|scroll|move|hover|point/.test(tool)) return "click";
  if (/type|key|press|write|paste/.test(tool)) return "type";
  if (/look|read|screen|find|observe|wait/.test(tool)) return "look";
  return "other";
}

export const STYLES = [
  { id: "globe", name: "Living globe" },
  { id: "wave", name: "Waveform ring" },
  { id: "eye", name: "Living eye" },
  { id: "rings", name: "Status rings" },
  { id: "liquid", name: "Liquid drop" },
  { id: "pixel", name: "Pixel buddy" },
] as const;

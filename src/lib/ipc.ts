import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Config = {
  provider: string;
  model: string;
  fast_model: string;
  base_url: string;
  speed: "default" | "fastest";
  max_steps: number;
  screenshot_max_width: number;
  grid: boolean;
  settle_seconds: number;
  keep_screenshots: number;
  use_ui_automation: boolean;
  type_by_paste: boolean;
  hotkey: string;
  mouse_speed: number;
  confirm_all_actions: boolean;
  mouse_interrupt: boolean;
  grab_selection: boolean;
  corner_failsafe: boolean;
  instructions: string;
  voice_enabled: boolean;
  voice_mode: "always" | "push";
  wake_word: boolean;
  wake_phrase: string;
  stt_provider: string;
  stt_local_model: string;
  stt_vocabulary: string;
  phone_contacts: string;
  remote_enabled: boolean;
  remote_port: number;
  stt_mappings: string;
  stt_model: string;
  stt_base_url: string;
  stt_language: string;
  mic_sensitivity: number;
  speak_replies: boolean;
  theme: "system" | "dark" | "light";
  accent: string;
  caption_background: string;
  caption_color: string;
  bar_position: "top" | "bottom" | "custom";
  bar_x: number | null;
  bar_y: number | null;
  bar_compact: boolean;
  bar_minimized: boolean;
  bar_auto_ball: boolean;
  bar_ball_style: string;
  show_in_capture: boolean;
  onboarded: boolean;
};

export type Provider = {
  id: string;
  label: string;
  group: string;
  kind: "open_ai" | "anthropic" | "codex" | "gemini_cli" | "open_code";
  auth: "key" | "key_or_o_auth" | "git_hub" | "account" | "none";
  base_url: string;
  default_model: string;
  fast_model: string;
  env_key: string;
  key_url: string;
  sign_in: string;
  exe: string;
  install: string;
  transcribes: boolean;
  note: string;
};

export type HistoryItem = { at: number; request: string; answer: string; ok: boolean; source: string };

export type AppState = {
  config: Config;
  providers: Provider[];
  key_sources: Record<string, string>;
  running: boolean;
  muted: boolean;
  listening: boolean;
  version: string;
  platform: string;
  history: HistoryItem[];
  status: string;
  uia: boolean;
  config_path: string;
};

export type AgentEvent = { kind: string; data: any };

export type SttModel = { id: string; label: string; size_mb: number; note: string; downloaded: boolean };

export const api = {
  state: () => invoke<AppState>("get_state"),
  saveConfig: (config: Config) => invoke<void>("save_config", { config }),
  setKey: (provider: string, key: string) => invoke<string>("set_key", { provider, key }),
  clearKey: (provider: string) => invoke<string>("clear_key", { provider }),
  listModels: (provider: string, baseUrl: string) => invoke<string[]>("list_models", { provider, baseUrl }),
  testModel: (config: Config) => invoke<{ reply: string; ms: number; model: string }>("test_model", { config }),
  accountStatus: (provider: string) =>
    invoke<{ installed: boolean; path: string | null; signed_in: boolean | null }>("account_status", { provider }),
  accountAction: (provider: string, action: "install" | "signin") => invoke<void>("account_action", { provider, action }),
  signInOpenRouter: () => invoke<string>("sign_in_openrouter"),
  submit: (text: string) => invoke<void>("submit", { text }),
  stop: () => invoke<void>("stop"),
  decide: (allow: boolean, note?: string) => invoke<boolean>("decide", { allow, note: note ?? null }),
  toggleMic: () => invoke<boolean>("toggle_mic"),
  listenNow: () => invoke<void>("listen_now"),
  newChat: () => invoke<void>("new_chat"),
  barFit: (width: number, height: number) => invoke<void>("bar_fit", { width, height }),
  openSettings: () => invoke<void>("open_settings"),
  openPhoneApp: () => invoke<void>("open_phone_app"),
  remoteInfo: () => invoke<RemoteInfo>("remote_info"),
  setRemote: (enabled: boolean) => invoke<void>("set_remote", { enabled }),
  resetRemote: () => invoke<void>("reset_remote"),
  hideBar: () => invoke<void>("hide_bar"),
  quit: () => invoke<void>("quit"),
  installedApps: () => invoke<string[]>("installed_apps"),
  setBarMinimized: (minimized: boolean) => invoke<void>("set_bar_minimized", { minimized }),
  sttModels: () => invoke<SttModel[]>("stt_models"),
  sttDownload: (id: string) => invoke<void>("stt_download", { id }),
  sttRemove: (id: string) => invoke<void>("stt_remove", { id }),
};

export function onAgent(fn: (e: AgentEvent) => void): Promise<UnlistenFn> {
  return listen<AgentEvent>("agent", (e) => fn(e.payload));
}

export function on<T>(name: string, fn: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(name, (e) => fn(e.payload));
}

/** Apply theme and accent from the config to the document. */
export function applyTheme(cfg: Pick<Config, "theme" | "accent">) {
  const root = document.documentElement;
  const dark =
    cfg.theme === "dark" || (cfg.theme === "system" && window.matchMedia("(prefers-color-scheme: dark)").matches);
  root.dataset.theme = dark ? "dark" : "light";
  root.style.setProperty("--accent", cfg.accent || "#7c5cff");
}

export function prettyHotkey(h: string): string {
  const mac = navigator.platform.toLowerCase().includes("mac");
  return h
    .split("+")
    .map((k) => {
      const l = k.toLowerCase();
      if (l === "control" || l === "ctrl") return mac ? "⌃" : "Ctrl";
      if (l === "alt" || l === "option") return mac ? "⌥" : "Alt";
      if (l === "shift") return mac ? "⇧" : "Shift";
      if (l === "super" || l === "meta" || l === "command" || l === "cmd" || l === "cmdorctrl") return mac ? "⌘" : "Win";
      return k.length === 1 ? k.toUpperCase() : k[0].toUpperCase() + k.slice(1);
    })
    .join(mac ? "" : "+");
}

export type RemoteInfo = {
  enabled: boolean;
  connected: number;
  link?: string;
  qr?: string;
  port?: number;
  address?: string;
  name?: string;
  error?: string;
};

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Pairing = { host: string; port: number; token: string; fingerprint: string; name: string };

export type Settings = {
  provider: string;
  model: string;
  base_url: string;
  stt_provider: string;
  review_all: boolean;
  ball: string;
  max_steps: number;
  target: "phone" | "computer";
  pairing: Pairing | null;
  onboarded: boolean;
  instructions: string;
};

export type Provider = {
  id: string;
  label: string;
  key_url: string;
  default_model: string;
  base_url: string;
  needs_key: boolean;
  local: boolean;
  note: string;
  has_key: boolean;
};

export type DeviceStatus = { platform: string; control: boolean; accessibility: boolean; error?: string };

export type AppState = {
  settings: Settings;
  providers: Provider[];
  device: DeviceStatus;
  remote_connected: boolean;
  stt_keys: Record<string, boolean>;
  version: string;
};

export const api = {
  state: () => invoke<AppState>("get_state"),
  save: (settings: Settings) => invoke<void>("save_settings", { settings }),
  setKey: (provider: string, key: string) => invoke<void>("set_key", { provider, key }),
  listModels: () => invoke<string[]>("list_models"),
  pair: (link: string) => invoke<{ name: string }>("pair", { link }),
  unpair: () => invoke<void>("unpair"),
  reconnect: () => invoke<void>("reconnect"),
  remote: (message: Record<string, unknown>) => invoke<void>("remote_send", { message }),
  run: (text: string) => invoke<void>("run_task", { text }),
  stop: () => invoke<void>("stop_task"),
  decide: (allow: boolean, note?: string) => invoke<boolean>("decide", { allow, note }),
  deviceStatus: () => invoke<DeviceStatus>("device_status"),
  openAccessibility: () => invoke<void>("open_accessibility_settings"),
  openAppSettings: () => invoke<void>("open_app_settings"),
  transcribe: (wav: string) => invoke<string>("transcribe", { wav }),
};

export function on<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => cb(e.payload));
}

export const isAndroid = /android/i.test(navigator.userAgent);
export const isIOS = /iphone|ipad|ipod/i.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);

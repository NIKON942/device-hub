import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

// Типи повторюють crates/hub-core/src/model.rs та app/src/hub.rs.
export type Kind = "mouse" | "buds" | "keyboard";
export type Link = "unknown" | "ready" | "asleep" | "absent" | "failed";
export type Part = "single" | "left" | "right" | "case";
export type Noise = "cancelling" | "off" | "transparency" | "transparencyVoice";
export type Scenario = "ready" | "low" | "asleep" | "absent" | "busy";
export type Theme = "system" | "light" | "dark";
export type Lang = "uk" | "en";

export interface Cell {
  part: Part;
  percent: number;
  charging: boolean | null;
}
export interface Dpi {
  x: number;
  y: number;
}
export type Details =
  | { type: "mouse"; dpi: Dpi | null; stages: Dpi[]; activeStage: number | null; pollingHz: number | null }
  | { type: "buds"; noise: Noise | null }
  | { type: "keyboard"; confirmed: boolean };

export interface Device {
  kind: Kind;
  link: Link;
  error: string | null;
  connection: "dongle" | "cable" | "bluetooth" | null;
  model: string | null;
  id: string | null;
  firmware: string | null;
  battery: Cell[];
  details: Details | null;
  /** Секунди Unix. */
  readAt: number | null;
}

export interface Settings {
  theme: Theme;
  language: Lang;
  block: boolean;
  blockOffset: number | null;
  lowBattery: boolean;
  lowThresholds: number[];
}

export interface Snapshot {
  devices: Device[];
  settings: Settings;
  autostart: boolean;
  conflicts: { kind: Kind; name: string }[];
  sim: Record<Kind, Scenario> | null;
}

export interface Api {
  snapshot(): Promise<Snapshot>;
  refresh(): Promise<void>;
  /** Помилки цих команд - коди з ключами `error.<код>`. */
  changeSettings(patch: Partial<Settings>): Promise<void>;
  setAutostart(on: boolean): Promise<void>;
  setScenario(kind: Kind, scenario: Scenario): Promise<void>;
  onChange(call: () => void): () => void;
  onPage(call: (page: string) => void): () => void;
}

/** Підписка, яку можна скасувати ще до того, як вона завершила вмикатися. */
function subscribe<T>(event: string, call: (payload: T) => void): () => void {
  const off = listen<T>(event, (e) => call(e.payload));
  return () => void off.then((stop) => stop());
}

const tauri: Api = {
  snapshot: () => invoke("snapshot"),
  refresh: () => invoke("refresh"),
  changeSettings: (patch) => invoke("change_settings", { patch }),
  setAutostart: (on) => invoke("set_autostart", { on }),
  setScenario: (kind, scenario) => invoke("set_scenario", { kind, scenario }),
  onChange: (call) => subscribe("changed", call),
  onPage: (call) => subscribe("page", call),
};

/** У звичайному браузері під час розробки замість програми працюють вигадані дані. */
export async function connect(): Promise<Api> {
  if (import.meta.env.DEV && !isTauri()) return (await import("./demo")).demo();
  return tauri;
}

import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Family } from "./models";

// Типи повторюють crates/hub-core/src/{model,change,settings}.rs та app/src/hub.rs.
export type Kind = "mouse" | "buds" | "keyboard";
/** Власний ID пристрою: `mouse/1532:009C`. */
export type DeviceId = `${Kind}/${string}`;
export type Link = "unknown" | "ready" | "asleep" | "absent" | "failed";
export type Part = "single" | "left" | "right" | "case";
export type Noise = "cancelling" | "off" | "transparency" | "transparencyVoice";
export type Scenario = "ready" | "low" | "asleep" | "absent" | "busy" | "refusing" | "bluetooth";
export type ColorName =
  | "bg"
  | "panel"
  | "line"
  | "cap"
  | "edge"
  | "well"
  | "text"
  | "muted"
  | "accent"
  | "accent-edge"
  | "on"
  | "ok"
  | "warn";
export type ThemeColors = Record<ColorName, string>;
export interface Theme {
  id: string;
  /** Порожня у вбудованих. */
  name: string;
  dark: boolean;
  colors: ThemeColors;
}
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

export type MouseButton = "left" | "right" | "wheel" | "topFront" | "topBack" | "topSingle" | "forward" | "back";
export type Click = "left" | "right" | "middle" | "back" | "forward";
/** Коди HID: біти модифікаторів (Ctrl 1, Shift 2, Alt 4, Win 8) і клавіша. */
export interface Combo {
  modifiers: number;
  usage: number;
}
export type ButtonAction =
  | { type: "disabled" | "dpiUp" | "dpiDown" | "dpiCycle" | "other" }
  | { type: "click"; button: Click }
  | ({ type: "key" } & Combo)
  | { type: "media"; usage: number };
export interface ButtonState {
  button: MouseButton;
  action: ButtonAction;
  raw: number[];
}
export interface MouseDetails {
  type: "mouse";
  dpi: Dpi | null;
  stages: Dpi[];
  activeStage: number | null;
  pollingHz: number | null;
  idleSeconds: number | null;
  lowPercent: number | null;
  serial: string | null;
  buttons: ButtonState[];
}

export type Equalizer = "natureBalance" | "bassBoost" | "clearVocals";
export type Side = "left" | "right";
export type Tap = "single" | "double" | "triple" | "longHold";
export type TapAction =
  | "none"
  | "playPause"
  | "previous"
  | "next"
  | "assistant"
  | "volumeUp"
  | "volumeDown"
  | "switchDevice"
  | "gameMode"
  | "other";
export interface Gesture {
  side: Side;
  tap: Tap;
  action: TapAction;
  rows: [number, number][];
  options: TapAction[];
}
export interface BudsDetails {
  type: "buds";
  noise: Noise | null;
  holdCycle: Noise[] | null;
  equalizer: Equalizer | null;
  gestures: Gesture[];
  wearDetection: boolean | null;
  gameMode: boolean | null;
  worn: boolean | null;
  sound: boolean | null;
}
export interface Lighting {
  mode: number;
  color: [number, number, number];
  colorful: boolean;
  brightness: number;
  speed: number;
  direction: number;
}
/** `key` - HID usage клавіші. */
export interface KeyColor {
  key: number;
  color: [number, number, number];
}
export interface Paint {
  colors: KeyColor[];
  brightness: number;
}
export type KeyClick = "left" | "right" | "middle" | "double" | "scrollUp" | "scrollDown" | "back" | "forward";
export type KeyAction =
  | { type: "disabled" }
  | ({ type: "key" } & Combo)
  | { type: "media"; usage: number }
  | { type: "mouse"; click: KeyClick }
  /** Макрос за місцем у пам'яті клавіатури. */
  | { type: "macro"; index: number }
  /** Дія, якої програма не розуміє: лише повертається на місце. */
  | { type: "other"; raw: [number, number, number, number] };
/** `key` - код HID, `button` - 1 ліва, 2 права, 4 середня. */
export type MacroStep =
  | { type: "down" | "up"; key: number }
  | { type: "press" | "release"; button: number }
  | { type: "pause"; ms: number }
  | { type: "other"; raw: [number, number, number, number] };
export interface KeyboardOptions {
  /** Win і Alt + Tab разом. `null` - заборонено щось одне, а що, джерела кажуть по-різному. */
  lockWindows: boolean | null;
  lockAltF4: boolean;
  /** 0 - ніколи, 1 - 1 хв, 2 - 5 хв, 3 - 30 хв, інше - ще не записували. */
  sleep: number;
  /** 1-5, інше - ще не записували. */
  response: number;
}
export interface Macro {
  /** Клавіатура її не зберігає, лише програма. */
  name: string;
  steps: MacroStep[];
  repeat: number;
}
/** `key` - HID usage фізичної клавіші. */
export interface KeyBind {
  key: number;
  action: KeyAction;
}
/** Картинка для екрана клавіатури: затримка кожного кадру й усі кадри поспіль, RGB565 у base64. */
export interface Picture {
  delays: number[];
  pixels: string;
}
export type Layer = "base" | "fn";
/** Прочитане з клавіатури через кабель і записане після того. Через донгл - останнє відоме. */
export interface KeyboardDetails {
  type: "keyboard";
  confirmed: boolean;
  /** Пам'ять клавіатури хоч раз прочитано. */
  recalled: boolean;
  /** Під час під'єднання вона світила не так, як записано. */
  elsewhere: boolean;
  effect: Lighting | null;
  paint: Paint | null;
  glow: "effect" | "paint" | null;
  base: KeyBind[] | null;
  fnLayer: KeyBind[] | null;
  /** За місцями. Порожнє місце - без кроків. */
  macros: Macro[] | null;
  options: KeyboardOptions | null;
  /** Остання команда бокової підсвітки. Чи світить вона, клавіатура не каже. */
  side: boolean | null;
  /** Остання картинка, яку записала програма. З клавіатури її не прочитати. */
  screen: { frames: number; at: number } | null;
  /** Записи, що обірвалися. */
  unsure: WriteKind[];
}
export type ChromaMode = "off" | "static" | "breathing" | "spectrum" | "wave" | "reactive" | "starlight";
export interface ChromaEffect {
  mode: ChromaMode;
  colors: [number, number, number][];
  speed: number;
  direction: number;
}
/** Клавіатура Razer. Ефект і кольори - останні, що записала програма: прочитати їх не можна. */
export interface ChromaDetails {
  type: "chroma";
  brightness: number | null;
  gameMode: boolean | null;
  effect: ChromaEffect | null;
  paint: KeyColor[] | null;
  glow: "effect" | "paint" | null;
}
/** Крім назви, прошивки й заряду, пристрій нічого не каже. */
export interface BasicDetails {
  type: "basic";
}
export type Details = MouseDetails | BudsDetails | KeyboardDetails | ChromaDetails | BasicDetails;

export type Change =
  | { type: "stages"; stages: Dpi[]; active: number }
  | { type: "polling"; hz: number }
  | { type: "idle"; seconds: number }
  | { type: "lowThreshold"; percent: number }
  | { type: "button"; button: MouseButton; action: ButtonAction }
  | { type: "restoreButtons" }
  | { type: "noise"; mode: Noise }
  | { type: "holdCycle"; modes: Noise[] }
  | { type: "equalizer"; preset: Equalizer }
  | { type: "gesture"; side: Side; tap: Tap; action: TapAction }
  | { type: "wearDetection" | "gameMode" | "find"; on: boolean }
  | { type: "lighting"; lighting: Lighting; again: boolean }
  | { type: "paint"; paint: Paint; again: boolean }
  | { type: "keymap"; layer: Layer; binds: KeyBind[]; again: boolean }
  | { type: "macros"; macros: Macro[] }
  | { type: "screen"; picture: Picture; again: boolean }
  | ({ type: "keyboardOptions" } & KeyboardOptions)
  | { type: "sideLight"; on: boolean }
  | { type: "keyboardClock" | "resetKeyboard" | "liveTry" }
  | { type: "chromaBrightness"; level: number }
  | { type: "chromaGame"; on: boolean }
  | { type: "chromaEffect"; effect: ChromaEffect; again: boolean }
  | { type: "chromaPaint"; colors: KeyColor[]; again: boolean }
  | { type: "connect" | "disconnect" | "takeSound" };

/** Тип команди запису. Дії Windows його не мають: пристрою вони нічого не пишуть. */
export const WRITE_KINDS = {
  stages: "mouseStages",
  polling: "mousePolling",
  idle: "mouseIdle",
  lowThreshold: "mouseThreshold",
  button: "mouseButton",
  restoreButtons: "mouseButton",
  noise: "budsNoise",
  holdCycle: "budsHold",
  equalizer: "budsEqualizer",
  gesture: "budsGesture",
  wearDetection: "budsWear",
  gameMode: "budsGame",
  find: "budsFind",
  lighting: "keyboardLight",
  paint: "keyboardPaint",
  macros: "keyboardMacros",
  keyboardOptions: "keyboardOptions",
  sideLight: "keyboardSide",
  keyboardClock: "keyboardClock",
  resetKeyboard: "keyboardReset",
  screen: "keyboardScreen",
  liveTry: "keyboardLive",
  chromaBrightness: "chromaBrightness",
  chromaGame: "chromaGame",
  chromaEffect: "chromaEffect",
  chromaPaint: "chromaPaint",
} as const;
export type WriteKind = (typeof WRITE_KINDS)[keyof typeof WRITE_KINDS] | "keyboardBase" | "keyboardFn";

/** `null` - дія Windows. */
export function writeKind(change: Change): WriteKind | null {
  if (change.type === "keymap") return change.layer === "fn" ? "keyboardFn" : "keyboardBase";
  return change.type in WRITE_KINDS ? WRITE_KINDS[change.type as keyof typeof WRITE_KINDS] : null;
}

export interface Device {
  device: DeviceId;
  kind: Kind;
  link: Link;
  error: string | null;
  connection: Connection | null;
  model: string | null;
  id: string | null;
  firmware: string | null;
  battery: Cell[];
  details: Details | null;
  /** Секунди Unix. */
  readAt: number | null;
}

export type Connection = "dongle" | "cable" | "bluetooth";
export type PopupData = "battery" | "connection" | "dpi" | "polling" | "noise" | "equalizer" | "lighting";
export type PopupButtons = "dpi" | "polling" | "noise" | "connect";
/** Що показує спливна панель. Порядок у списку - порядок на панелі. */
export interface PopupDevice {
  device: DeviceId;
  shown: boolean;
  data: PopupData[];
  buttons: PopupButtons[];
}

export type TurnAction = "volume" | "tracks" | "desktops" | "arrows" | "scroll" | "scrollVertical" | "nothing";
export type PressAction = "screenshot" | "mute" | "playPause" | "nothing";
/** Дії коліщатка клавіатури. `volume` і `mute` - як без програми. */
export interface Wheel {
  on: boolean;
  turn: TurnAction;
  press: PressAction;
  altTurn: TurnAction;
  ctrlTurn: TurnAction;
  shiftTurn: TurnAction;
  ctrlAltTurn: TurnAction;
  pauseFullscreen: boolean;
}

/** Через донгл клавіатура має інші команди, тому й згоди там окремі. */
export interface Consents {
  main: WriteKind[];
  dongle: WriteKind[];
}

export const kindOf = (device: DeviceId) => device.split("/")[0] as Kind;

export function consentsOf(settings: Settings, { device, kind, connection }: Device): WriteKind[] {
  return settings.consents[device]?.[kind === "keyboard" && connection === "dongle" ? "dongle" : "main"] ?? [];
}

/** Жива підсвітка клавіатури. */
export interface Live {
  mode: "off" | "music" | "animation";
  scheme: "traffic" | "rainbow" | "gradient" | "cycle" | "color" | "pulse";
  animation: "wave" | "breathe" | "ripple" | "rain" | "stars";
  color: [number, number, number];
  brightness: number;
  speed: number;
  sensitivity: number;
  darkLocked: boolean;
  darkDisplay: boolean;
}

/** Що програма робить сама, коли кнопка миші надсилає F13-F24. */
export interface Helper {
  /** HID usage. */
  key: number;
  action: { type: "macro"; macro: Macro } | { type: "launch"; path: string; args: string };
}

export interface Settings {
  /** `system` або назва однієї теми. */
  theme: string;
  lightTheme: string;
  darkTheme: string;
  /** Власні теми. */
  themes: Theme[];
  language: Lang;
  /** Ширина бічної панелі, пікселі. */
  sideWidth: number;
  block: boolean;
  blockOffset: number | null;
  lowBattery: boolean;
  lowThresholds: number[];
  /** Типи запису, які кожен пристрій власника вже підтвердив. */
  consents: Partial<Record<DeviceId, Consents>>;
  hotkeys: { connect: Combo | null; noise: Combo | null };
  wheel: Wheel;
  helpers: { pauseFullscreen: boolean; list: Helper[] };
  live: Live;
  /** Порожній список програма замінює типовим. */
  popup: PopupDevice[];
}

export interface Snapshot {
  devices: Device[];
  settings: Settings;
  autostart: boolean;
  conflicts: { family: Family; name: string }[];
  sim: Record<DeviceId, Scenario> | null;
  /** Як закінчилася остання зміна пристрою. */
  writes: Partial<Record<DeviceId, { state: "pending" | "applied" | "failed"; error: string | null }>>;
  hotkeysTaken: ("connect" | "noise")[];
  /** Клавіші дій миші, які тримає інша програма. */
  helpersTaken: number[];
  /** Кнопка миші не змогла запустити програму. */
  launchFailed: boolean;
  wheelState: "off" | "on" | "noKeyboard" | "paused" | "failed" | "simulated";
  /** Запущено AutoHotkey. */
  autohotkey: boolean;
  /** Навушники, мабуть, дзвонять. */
  ringing: boolean;
  /** Скільки відсотків картинки вже на екрані клавіатури. */
  progress: Partial<Record<DeviceId, number>>;
  liveState: "off" | "on" | "dark" | "unchecked" | "noCable" | "taken" | "unfinished" | "failed";
  version: string;
  /** Налаштування лежать поряд із програмою. */
  portable: boolean;
}

export type Update = { state: "none" | "latest" } | { state: "newer"; version: string; /** Чи може програма встановити її сама. */ install: boolean };

/** Перебіг оновлення. Після `installing` програма закривається й відкривається новою. */
export type UpdateStage = { stage: "loading"; percent: number } | { stage: "waiting" | "installing" };

/** Картинка з бібліотеки: сам файл лежить у програми. */
export interface Kept {
  name: string;
  /** MIME. */
  kind: string;
  crop: { zoom: number; x: number; y: number };
  /** `data:image/...` */
  thumb: string;
}
export interface Library {
  /** Від найновішої. */
  list(): Promise<(Kept & { id: number })[]>;
  /** Повертає номер. Такий самий файл удруге лише міняє обрізання. */
  add(entry: Kept, file: ArrayBuffer): Promise<number>;
  file(id: number): Promise<ArrayBuffer>;
  remove(id: number): Promise<void>;
}

export interface Api {
  snapshot(): Promise<Snapshot>;
  refresh(): Promise<void>;
  /** Помилки цих команд - коди з ключами `error.<код>`. */
  changeSettings(patch: Partial<Settings>): Promise<void>;
  setAutostart(on: boolean): Promise<void>;
  /** Помилка - до пристрою нічого не пішло. Код `consent` - спершу спитати власника. */
  /** `connection` - те, яке бачить власник: якщо пристрій уже на іншому, запису не буде. */
  apply(device: DeviceId, change: Change, confirmed: boolean, connection: Connection | null): Promise<void>;
  setScenario(device: DeviceId, scenario: Scenario): Promise<void>;
  /** Якими кольорами клавіатура світить цієї миті. Лише читання. */
  colors(device: DeviceId): Promise<KeyColor[]>;
  library: Library;
  /** Спливна панель картинкою PNG, намальована самою програмою. `null` у браузері. */
  popupPicture(scale: number): Promise<ArrayBuffer | null>;
  /** Вікно вибору програми. `null` - передумали. */
  pickProgram(): Promise<string | null>;
  /** Питає GitHub про останній реліз. Лише за натисканням кнопки. */
  checkUpdate(): Promise<Update>;
  /** Завантажує цю версію, звіряє підпис і встановлює. Якщо вдалося, програма перезапускається. */
  installUpdate(version: string): Promise<void>;
  onUpdate(call: (stage: UpdateStage) => void): () => void;
  /** Відкриває сторінку релізу в браузері. */
  openRelease(): Promise<void>;
  onChange(call: () => void): () => void;
  onPage(call: (page: string) => void): () => void;
}

/** Підписка, яку можна скасувати ще до того, як вона завершила вмикатися. */
function subscribe<T>(event: string, call: (payload: T) => void): () => void {
  const off = listen<T>(event, (e) => call(e.payload));
  return () => void off.then((stop) => stop());
}

/** Опис і файл одним двійковим запитом: у JSON файл став би вчетверо більшим. */
function packed(entry: Kept, file: ArrayBuffer): Uint8Array {
  const head = new TextEncoder().encode(JSON.stringify(entry));
  const all = new Uint8Array(4 + head.length + file.byteLength);
  new DataView(all.buffer).setUint32(0, head.length, true);
  all.set(head, 4);
  all.set(new Uint8Array(file), 4 + head.length);
  return all;
}

const tauri: Api = {
  snapshot: () => invoke("snapshot"),
  refresh: () => invoke("refresh"),
  changeSettings: (patch) => invoke("change_settings", { patch }),
  setAutostart: (on) => invoke("set_autostart", { on }),
  apply: (device, change, confirmed, connection) => invoke("apply_change", { device, change, confirmed, connection }),
  setScenario: (device, scenario) => invoke("set_scenario", { device, scenario }),
  colors: (device) => invoke("colors_now", { device }),
  library: {
    list: () => invoke("library_list"),
    add: (entry, file) => invoke("library_add", packed(entry, file)),
    file: (id) => invoke("library_file", { id }),
    remove: (id) => invoke("library_remove", { id }),
  },
  popupPicture: (scale) => invoke("popup_picture", { scale }),
  pickProgram: () => invoke("pick_program"),
  checkUpdate: () => invoke("check_update"),
  installUpdate: (version) => invoke("install_update", { version }),
  onUpdate: (call) => subscribe("update", call),
  openRelease: () => invoke("open_release"),
  onChange: (call) => subscribe("changed", call),
  onPage: (call) => subscribe("page", call),
};

/** У звичайному браузері під час розробки замість програми працюють вигадані дані. */
export async function connect(): Promise<Api> {
  if (import.meta.env.DEV && !isTauri()) return (await import("./demo")).demo();
  return tauri;
}

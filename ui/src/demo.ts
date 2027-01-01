import { type Api, type ButtonState, type Change, type Details, type Device, type DeviceId, type Gesture, type Kept, type Kind, type PopupDevice, type Scenario, type Snapshot, kindOf, writeKind } from "./api";
import { frame, KEYS } from "./effects";

const BUTTONS: ButtonState[] = [
  { button: "left", action: { type: "click", button: "left" }, raw: [1, 1, 1, 0, 0, 0, 0] },
  { button: "right", action: { type: "click", button: "right" }, raw: [1, 1, 2, 0, 0, 0, 0] },
  { button: "wheel", action: { type: "click", button: "middle" }, raw: [1, 1, 3, 0, 0, 0, 0] },
  { button: "topFront", action: { type: "dpiUp" }, raw: [6, 1, 1, 0, 0, 0, 0] },
  { button: "topBack", action: { type: "dpiDown" }, raw: [6, 1, 2, 0, 0, 0, 0] },
  { button: "forward", action: { type: "key", modifiers: 3, usage: 0x10 }, raw: [2, 2, 3, 0x10, 0, 0, 0] },
  { button: "back", action: { type: "click", button: "back" }, raw: [1, 1, 4, 0, 0, 0, 0] },
];
const GESTURES = (["left", "right"] as const).flatMap((side): Gesture[] => [
  { side, tap: "single", action: "playPause", rows: [[1, 1]], options: ["none", "playPause"] },
  { side, tap: "double", action: side === "left" ? "previous" : "next", rows: [[1, 5]], options: ["none", "playPause", "previous", "next"] },
  { side, tap: "triple", action: "none", rows: [[1, 0]], options: ["none", "assistant", "gameMode"] },
  { side, tap: "longHold", action: "none", rows: [[1, 0]], options: ["none", "volumeUp", "volumeDown", "switchDevice"] },
]);

/** Назви ті самі, що й у `HUB_SIM`. */
type Name = Kind | "huntsman" | "k235";
export const IDS = { mouse: "mouse/1532:009C", buds: "buds/063810", keyboard: "keyboard/0C45:800A", huntsman: "keyboard/1532:0257", k235: "keyboard/K235" } as const satisfies Record<Name, DeviceId>;
const KINDS: Kind[] = ["mouse", "buds", "keyboard"];
const NAMES = Object.keys(IDS) as Name[];
const nameOf = (id: DeviceId) => NAMES.find((n) => IDS[n] === id)!;
/** Сценарій кожного пристрою. Непідтверджених моделей немає, доки їх не назвали. */
export const scenarios = (of: Partial<Record<Name, Scenario>> = {}) =>
  Object.fromEntries(NAMES.flatMap((n) => (of[n] || (KINDS as Name[]).includes(n) ? [[IDS[n], of[n] ?? "ready"]] : []))) as Record<DeviceId, Scenario>;

const POPUP: PopupDevice[] = KINDS.map((kind) => ({ device: IDS[kind], shown: true, data: ["battery"], buttons: [] }));

const now = () => Math.floor(Date.now() / 1000);

const READY: Record<Name, Omit<Device, "device" | "kind" | "link" | "error" | "readAt">> = {
  mouse: {
    connection: "dongle",
    model: "DeathAdder V2 X HyperSpeed",
    id: "1532:009C",
    firmware: "1.4",
    battery: [{ part: "single", percent: 64, charging: null }],
    details: {
      type: "mouse",
      dpi: { x: 1600, y: 1600 },
      stages: [400, 800, 1600, 3200, 6400].map((x) => ({ x, y: x })),
      activeStage: 2,
      pollingHz: 1000,
      idleSeconds: 300,
      lowPercent: 15,
      serial: "DEMO000000000001",
      buttons: BUTTONS,
    },
  },
  buds: {
    connection: "bluetooth",
    model: "OPPO Enco Air2 Pro",
    id: "063810",
    firmware: "119.119.104",
    battery: [
      { part: "left", percent: 80, charging: false },
      { part: "right", percent: 75, charging: false },
      { part: "case", percent: 60, charging: true },
    ],
    details: {
      type: "buds",
      noise: "cancelling",
      holdCycle: ["cancelling", "transparency"],
      equalizer: "natureBalance",
      gestures: GESTURES,
      wearDetection: true,
      gameMode: false,
      worn: true,
      sound: true,
    },
  },
  keyboard: {
    connection: "cable",
    model: "AULA S75 Pro",
    id: "0C45:800A",
    firmware: "1.10",
    battery: [],
    details: {
      type: "keyboard",
      confirmed: true,
      recalled: true,
      elsewhere: false,
      effect: null,
      paint: { colors: [], brightness: 5 },
      glow: null,
      base: [],
      fnLayer: [],
      macros: [],
      options: { lockWindows: false, lockAltF4: false, sleep: 0, response: 1 },
      side: null,
      screen: null,
      unsure: [],
    },
  },
  huntsman: {
    connection: "cable",
    model: "Razer Huntsman Mini",
    id: "1532:0257",
    firmware: "2.1",
    battery: [],
    details: { type: "chroma", brightness: 178, gameMode: false, effect: null, paint: null, glow: null },
  },
  k235: {
    connection: "dongle",
    model: "Wireless Keyboard K235",
    // Справжнього ID джерела не називають.
    id: "046D:FFFF",
    firmware: "12.34.B0056",
    battery: [{ part: "single", percent: 70, charging: null }],
    details: { type: "basic" },
  },
};

export function device(name: Name, scenario: Scenario): Device {
  const kind = kindOf(IDS[name]);
  const ready: Device = { ...READY[name], device: IDS[name], kind, link: "ready", error: null, readAt: now() };
  switch (scenario) {
    case "ready":
    case "refusing":
      return ready;
    case "bluetooth":
      return kind === "buds" ? ready : { ...ready, connection: "bluetooth", battery: [{ part: "single", percent: 64, charging: null }] };
    case "low":
      if (name === "keyboard") return { ...ready, connection: "dongle", battery: [{ part: "single", percent: 9, charging: null }] };
      return { ...ready, battery: ready.battery.map((c) => ({ ...c, percent: 9 })) };
    case "asleep":
      return { ...ready, link: "asleep", error: "asleep", readAt: now() - 3600 };
    case "busy":
      return { ...ready, link: "failed", error: "channelBusy" };
    case "absent":
      return { ...ready, link: "absent", error: "notFound", battery: [], details: null, connection: null, readAt: null };
  }
}

/** Те саме, що зробив би пристрій. */
function changed(details: Details, change: Change): Details {
  if (details.type === "mouse") {
    switch (change.type) {
      case "stages":
        return { ...details, stages: change.stages, activeStage: change.active, dpi: change.stages[change.active]! };
      case "polling":
        return { ...details, pollingHz: change.hz };
      case "idle":
        return { ...details, idleSeconds: change.seconds };
      case "lowThreshold":
        return { ...details, lowPercent: change.percent };
      case "button":
        return {
          ...details,
          buttons: details.buttons.map((b) => (b.button === change.button ? { ...b, action: change.action } : b)),
        };
      case "restoreButtons":
        return { ...details, buttons: BUTTONS };
    }
  }
  if (details.type === "buds") {
    switch (change.type) {
      case "noise":
        return { ...details, noise: change.mode };
      case "holdCycle":
        return { ...details, holdCycle: change.modes };
      case "equalizer":
        return { ...details, equalizer: change.preset };
      case "gesture": {
        const { side, tap, action } = change;
        return { ...details, gestures: details.gestures.map((g) => (g.side === side && g.tap === tap ? { ...g, action } : g)) };
      }
      case "wearDetection":
        return { ...details, wearDetection: change.on };
      case "gameMode":
        return { ...details, gameMode: change.on };
      case "takeSound":
        return { ...details, sound: true };
    }
  }
  if (details.type === "keyboard") {
    switch (change.type) {
      case "lighting":
        return { ...details, effect: change.lighting, glow: "effect", elsewhere: false };
      case "paint":
        return { ...details, paint: change.paint, glow: "paint", elsewhere: false };
      case "keyboardOptions": {
        const { type: _, ...options } = change;
        return { ...details, options };
      }
      case "resetKeyboard":
        return { ...details, base: [], fnLayer: [], macros: [], options: { lockWindows: false, lockAltF4: false, sleep: 0, response: 1 }, effect: { mode: 11, color: [255, 255, 255], colorful: true, brightness: 5, speed: 3, direction: 0 }, glow: "effect" };
      case "sideLight":
        return { ...details, side: change.on };
      case "screen":
        return { ...details, screen: { frames: change.picture.delays.length, at: Math.round(Date.now() / 1000) } };
      case "macros":
        return { ...details, macros: change.macros };
      case "keymap":
        return { ...details, [change.layer === "fn" ? "fnLayer" : "base"]: change.binds };
    }
  }
  if (details.type === "chroma") {
    switch (change.type) {
      case "chromaBrightness":
        return { ...details, brightness: change.level };
      case "chromaGame":
        return { ...details, gameMode: change.on };
      case "chromaEffect":
        return { ...details, effect: change.effect, glow: "effect" };
      case "chromaPaint":
        return { ...details, paint: change.colors, glow: "paint" };
    }
  }
  return details;
}

export function demo(start: Partial<Snapshot> = {}): Api {
  const sim = start.sim ?? scenarios();
  let state: Snapshot = {
    devices: [],
    settings: {
      theme: "system",
      lightTheme: "light",
      darkTheme: "dark",
      themes: [],
      language: "uk",
      sideWidth: 180,
      block: true,
      blockOffset: null,
      lowBattery: true,
      lowThresholds: [20, 10],
      consents: {},
      hotkeys: { connect: null, noise: null },
      live: { mode: "off", scheme: "rainbow", animation: "wave", color: [0, 160, 255], brightness: 5, speed: 3, sensitivity: 3, darkLocked: false, darkDisplay: false },
      helpers: { pauseFullscreen: true, list: [] },
      wheel: { on: false, turn: "volume", press: "screenshot", altTurn: "tracks", ctrlTurn: "arrows", shiftTurn: "scroll", ctrlAltTurn: "desktops", pauseFullscreen: true },
      popup: NAMES.filter((n) => sim[IDS[n]]).map((n) => POPUP.find((p) => p.device === IDS[n]) ?? { device: IDS[n], shown: true, data: [n === "k235" ? "battery" : "connection"], buttons: [] }),
    },
    autostart: false,
    version: "0.4.1",
    portable: false,
    conflicts: [],
    writes: {},
    progress: {},
    liveState: "off",
    hotkeysTaken: [],
    helpersTaken: [],
    launchFailed: false,
    wheelState: "off",
    autohotkey: false,
    ringing: false,
    ...start,
    sim,
  };
  const memory = Object.fromEntries(NAMES.map((n) => [n, READY[n].details])) as Record<Name, Details | null>;
  const calls = new Set<() => void>();
  let shelf: { item: Kept & { id: number }; file: ArrayBuffer }[] = [];
  const change = async (patch: Partial<Snapshot>) => {
    state = { ...state, ...patch };
    calls.forEach((call) => call());
  };
  return {
    snapshot: async () => {
      const now = (k: Name) => {
        const d = device(k, state.sim![IDS[k]]!);
        return { ...d, details: d.details && memory[k] };
      };
      return { ...state, devices: NAMES.filter((n) => (KINDS as Name[]).includes(n) || (state.sim![IDS[n]] ?? "absent") !== "absent").map(now) };
    },
    refresh: () => change({}),
    changeSettings: (patch) => change({ settings: { ...state.settings, ...patch, ...(patch.popup?.length === 0 && { popup: POPUP }) } }),
    popupPicture: async () => null,
    colors: async (id) => {
      const d = memory[nameOf(id)];
      if (d?.type !== "keyboard" || state.sim![id] !== "ready") throw "onlyCable";
      if (d.glow === "paint") {
        const lit = new Map(d.paint?.colors.map((c) => [c.key, c.color]));
        return KEYS.map(({ code }) => ({ key: code, color: lit.get(code) ?? [0, 0, 0] }));
      }
      const now = frame(d.effect ?? { mode: 11, color: [255, 255, 255], colorful: true, brightness: 5, speed: 3, direction: 0 }, performance.now() / 1000);
      return KEYS.map(({ code }, i) => ({ key: code, color: now[i] ?? [0, 0, 0] }));
    },
    library: {
      list: async () => shelf.map((s) => s.item).reverse(),
      add: async (entry, file) => {
        const same = shelf.find((s) => s.item.name === entry.name && s.file.byteLength === file.byteLength);
        const id = same?.item.id ?? Math.max(0, ...shelf.map((s) => s.item.id)) + 1;
        const next = { item: { ...entry, id }, file };
        shelf = same ? shelf.map((s) => (s === same ? next : s)) : [...shelf, next];
        return id;
      },
      file: async (id) => {
        const found = shelf.find((s) => s.item.id === id);
        if (!found) throw "library";
        return found.file;
      },
      remove: async (id) => void (shelf = shelf.filter((s) => s.item.id !== id)),
    },
    checkUpdate: async () => ({ state: "newer", version: "9.9.9", install: true }),
    installUpdate: async () => {},
    onUpdate: () => () => {},
    openRelease: async () => {},
    pickProgram: async () => "C:\\Example\\app.exe",
    setAutostart: (autostart) => change({ autostart }),
    apply: async (id, asked, confirmed, connection) => {
      const name = nameOf(id);
      const kind = kindOf(id);
      if (asked.type === "connect" || asked.type === "disconnect") {
        return change({ sim: { ...state.sim!, [id]: asked.type === "connect" ? "ready" : "absent" } });
      }
      const write = writeKind(asked);
      const list = kind === "keyboard" && connection === "dongle" ? "dongle" : "main";
      const all = state.settings.consents[id] ?? { main: [], dongle: [] };
      const consents = all[list];
      const ask = asked.type === "find" ? asked.on : write && !consents.includes(write);
      if (write && device(name, state.sim![id]!).connection !== connection) throw "moved";
      if (ask && !confirmed) throw "consent";
      if (state.sim![id] === "refusing") {
        return change({ writes: { ...state.writes, [id]: { state: "failed", error: { mouse: "notSupported", buds: "notWorn", keyboard: "refused" }[kind] } } });
      }
      if (asked.type === "find") state = { ...state, ringing: asked.on };
      memory[name] = changed(memory[name]!, asked);
      const known = write && !consents.includes(write) ? [...consents, write] : consents;
      await change({
        settings: { ...state.settings, consents: { ...state.settings.consents, [id]: { ...all, [list]: known } } },
        writes: { ...state.writes, [id]: { state: "applied", error: null } },
      });
    },
    setScenario: (id, scenario) => change({ sim: { ...state.sim!, [id]: scenario } }),
    onChange: (call) => {
      calls.add(call);
      return () => calls.delete(call);
    },
    onPage: () => () => {},
  };
}

import type { Api, Device, Kind, Scenario, Snapshot } from "./api";

const now = () => Math.floor(Date.now() / 1000);

const READY: Record<Kind, Omit<Device, "kind" | "link" | "error" | "readAt">> = {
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
    details: { type: "buds", noise: "cancelling" },
  },
  keyboard: {
    connection: "cable",
    model: "AULA S75 Pro",
    id: "0C45:800A",
    firmware: "1.10",
    battery: [],
    details: { type: "keyboard", confirmed: true },
  },
};

export function device(kind: Kind, scenario: Scenario): Device {
  const ready: Device = { ...READY[kind], kind, link: "ready", error: null, readAt: now() };
  switch (scenario) {
    case "ready":
      return ready;
    case "low":
      return { ...ready, battery: ready.battery.map((c) => ({ ...c, percent: 9 })) };
    case "asleep":
      return { ...ready, link: "asleep", error: "asleep", readAt: now() - 3600 };
    case "busy":
      return { ...ready, link: "failed", error: "channelBusy" };
    case "absent":
      return { ...ready, link: "absent", error: "notFound", battery: [], details: null, connection: null, readAt: null };
  }
}

export function demo(start: Partial<Snapshot> = {}): Api {
  const sim: Record<Kind, Scenario> = start.sim ?? { mouse: "ready", buds: "ready", keyboard: "ready" };
  let state: Snapshot = {
    devices: [],
    settings: {
      theme: "system",
      language: "uk",
      block: true,
      blockOffset: null,
      lowBattery: true,
      lowThresholds: [20, 10],
    },
    autostart: false,
    conflicts: [],
    ...start,
    sim,
  };
  const calls = new Set<() => void>();
  const change = async (patch: Partial<Snapshot>) => {
    state = { ...state, ...patch };
    calls.forEach((call) => call());
  };
  return {
    snapshot: async () => {
      const kinds: Kind[] = ["mouse", "buds", "keyboard"];
      return { ...state, devices: kinds.map((k) => device(k, state.sim![k])) };
    },
    refresh: () => change({}),
    changeSettings: (patch) => change({ settings: { ...state.settings, ...patch } }),
    setAutostart: (autostart) => change({ autostart }),
    setScenario: (kind, scenario) => change({ sim: { ...state.sim!, [kind]: scenario } }),
    onChange: (call) => {
      calls.add(call);
      return () => calls.delete(call);
    },
    onPage: () => () => {},
  };
}

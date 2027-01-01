// Еталонні байти для crates/dev-aula: їх складає сам код AULA Toolkit з vendor/, драйвер працює на
// підставному порту. Справжніх пристроїв скрипт не торкається: node-hid замінено порожнім модулем.
// Запуск з кореня: node scripts/aula-fixtures.mjs
import { mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { rolldown } from "rolldown";

const source = resolve("vendor/AulaToolkit/src");
const build = resolve("target/aula-fixtures");
mkdirSync(build, { recursive: true });
writeFileSync(`${build}/no-hid.mjs`, "export default {};\n");
writeFileSync(
  `${build}/entry.mjs`,
  `export * as P from "@shared/protocols/aula04";
export { S75PRO } from "@shared/models/s75pro";
export { Aula04Driver } from "${source.replaceAll("\\", "/")}/main/hid/drivers/aula04Driver";
`,
);
const bundle = await rolldown({
  input: `${build}/entry.mjs`,
  platform: "node",
  resolve: { alias: { "@shared": `${source}/shared`, "node-hid": `${build}/no-hid.mjs` } },
});
await bundle.write({ file: `${build}/bundle.mjs`, format: "esm" });
const { P, S75PRO, Aula04Driver } = await import(pathToFileURL(`${build}/bundle.mjs`));

const hex = (bytes) => Buffer.from(bytes).toString("hex");

/** Те саме через донгл: кадри, на кожен з яких приходить відлуння. */
async function framed(call) {
  const frames = [];
  const dongle = {
    exclusive: (run) => run(),
    flushInput() {},
    write: async (_id, bytes) => void frames.push(hex(bytes)),
    nextInput: async () => Buffer.from(frames.at(-1), "hex"),
  };
  await call(new Aula04Driver(S75PRO, { dongle, screenCandidates: [] }, { log() {} }));
  return frames;
}

/** Усе, що драйвер надсилає під час однієї дії, по пакетах. */
async function sent(call) {
  const packets = [];
  const main = {
    exclusive: (run) => run(),
    sendFeature: async (_id, bytes) => void packets.push(hex(bytes)),
    // Відповідь "прийнято": номер звіту, далі відлуння команди.
    getFeature: async () => Buffer.from([0, ...Buffer.from(packets.at(-1), "hex").subarray(0, 3), 1, ...new Uint8Array(60)]),
  };
  const driver = new Aula04Driver(S75PRO, { main, screenCandidates: [] }, { log() {} });
  await call(driver);
  return packets;
}

const effects = [
  { mode: 1, color: [255, 90, 31], colorful: false, brightness: 5, speed: 3, direction: 0 },
  { mode: 7, color: [255, 0, 128], colorful: false, brightness: 4, speed: 2, direction: 1 },
  { mode: 10, color: [0, 0, 0], colorful: true, brightness: 1, speed: 5, direction: 2 },
  { mode: 19, color: [1, 2, 3], colorful: true, brightness: 0, speed: 0, direction: 0 },
  { mode: 0, color: [255, 255, 255], colorful: false, brightness: 5, speed: 3, direction: 0 },
];
const every = S75PRO.layout.map((k, i) => ({ key: k.code, color: [i, 255 - i, (i * 7) % 256] }));
const paints = [
  { colors: [], brightness: 5 },
  { colors: [{ key: 0x29, color: [1, 2, 3] }, { key: 0x4f, color: [255, 0, 127] }], brightness: 3 },
  { colors: every, brightness: 5 },
];
const MOUSE = { left: 1, right: 3, middle: 2, double: 4, scrollUp: 5, scrollDown: 6, back: 7, forward: 8 };
const toolkitAction = (a) =>
  ({
    disabled: () => ({ type: "disable" }),
    key: () => ({ type: "key", code: a.usage, mods: a.modifiers }),
    media: () => ({ type: "media", usage: a.usage }),
    mouse: () => ({ type: "mouse", id: MOUSE[a.click] }),
    macro: () => ({ type: "macro", index: a.index, mode: 1, loops: 1 }),
  })[a.type]();
const keymaps = [
  [],
  // Початкові бінди власника на шарі Fn.
  [
    { key: 0x2c, action: { type: "media", usage: 0xcd } },
    { key: 0x36, action: { type: "media", usage: 0xb6 } },
    { key: 0x37, action: { type: "media", usage: 0xb5 } },
  ],
  [
    { key: 0x29, action: { type: "key", modifiers: 0, usage: 0x29 } },
    { key: 0x04, action: { type: "key", modifiers: 5, usage: 0x05 } },
    { key: 0x39, action: { type: "key", modifiers: 0, usage: 0xe0 } },
    { key: 0x3a, action: { type: "key", modifiers: 2, usage: 0xe3 } },
    { key: 0x4c, action: { type: "disabled" } },
    { key: 0x51, action: { type: "media", usage: 0x192 } },
  ],
  Object.keys(MOUSE).map((click, i) => ({ key: 0x04 + i, action: { type: "mouse", click } })),
  [0, 7, 99].map((index, i) => ({ key: 0x04 + i, action: { type: "macro", index } })),
];
const tap = (key) => [{ type: "down", key }, { type: "pause", ms: 30 }, { type: "up", key }];
const macro = (...steps) => ({ name: "", steps, repeat: 1 });
const macros = [
  [],
  [macro(...tap(0x04))],
  // Порожнє місце посередині, модифікатори, миша, довга пауза.
  [
    macro({ type: "down", key: 0xe0 }, ...tap(0x06), { type: "up", key: 0xe0 }),
    macro(),
    macro({ type: "press", button: 1 }, { type: "pause", ms: 65535 }, { type: "release", button: 1 }, { type: "press", button: 4 }, { type: "release", button: 4 }),
  ],
  // Кінець даних рівно на межі пакета (448 байтів) і рівно на межі кадру донгла (420).
  [macro(...tap(0x05), ...tap(0x06), ...tap(0x07), { type: "pause", ms: 10 })],
  [macro(...tap(0x05))],
  // Найдовший, який ми дозволяємо: 48 пакетів.
  [macro(...Array.from({ length: 325 }, () => ({ type: "down", key: 0x04 })), ...Array.from({ length: 325 }, () => ({ type: "up", key: 0x04 })))],
];
const EVENTS = { down: "KEY_DOWN", up: "KEY_UP", press: "MOUSE_DOWN", release: "MOUSE_UP" };
const options = [
  { lockWindows: false, lockAltF4: false, sleep: 0, response: 1 },
  { lockWindows: true, lockAltF4: false, sleep: 3, response: 5 },
  { lockWindows: false, lockAltF4: true, sleep: 1, response: 2 },
];
const toolkitOptions = (o) => ({ winLock: +o.lockWindows, altTab: +o.lockWindows, altF4: +o.lockAltF4, sleep: o.sleep, response: o.response });
// Рік, місяць, день, година, хвилина, секунда, день тижня від неділі.
const clock = [
  [26, 12, 31, 23, 59, 58, 4],
  [27, 1, 3, 0, 5, 9, 0],
];
/** Драйвер бере поточний час сам, тож на час виклику підставляємо свій. */
let turn = Promise.resolve();
const at = (time, call) => (turn = turn.then(() => during(time, call)));
async function during([y, mo, d, h, mi, s], call) {
  const Real = globalThis.Date;
  globalThis.Date = class extends Real {
    constructor() {
      super(2000 + y, mo - 1, d, h, mi, s);
    }
  };
  try {
    await call();
  } finally {
    globalThis.Date = Real;
  }
}
/** Екран: сама картинка завелика для файлу, тож лишаємо початок і суму. */
const FRAME = 135 * 240 * 2;
async function screen(delays) {
  const pixels = Uint8Array.from({ length: FRAME * delays.length }, (_, i) => i % 251);
  const chunks = [];
  const packets = [];
  const main = {
    exclusive: (run) => run(),
    sendFeature: async (_id, bytes) => void packets.push(hex(bytes)),
    getFeature: async () => Buffer.from([0, ...Buffer.from(packets.at(-1), "hex").subarray(0, 3), 1, ...new Uint8Array(60)]),
  };
  const driver = new Aula04Driver(S75PRO, { main, screenCandidates: [] }, { log() {} });
  driver.ports.screen = { flushInput() {}, write: async (_id, bytes) => void chunks.push(Uint8Array.from(bytes)), nextInput: async () => new Uint8Array(64) };
  await driver.uploadScreen(delays.map((delayMs, i) => ({ delayMs, pixels: pixels.subarray(i * FRAME, (i + 1) * FRAME) })));
  const image = Buffer.concat(chunks);
  // Початок, команда, кінець.
  if (packets.length !== 3 || !packets[0].startsWith("0418") || !packets[2].startsWith("0402")) throw new Error(packets.join());
  return { delays, header: packets[1], size: image.length, head: hex(image.subarray(0, 512)), sum: image.reduce((s, b) => (Math.imul(s, 31) + b) >>> 0, 0), chunks: chunks.length };
}
async function live() {
  const packets = [];
  const main = {
    exclusive: (run) => run(),
    sendFeature: async (_id, bytes) => void packets.push(hex(bytes)),
    getFeature: async () => Buffer.from([0, ...Buffer.from(packets.at(-1), "hex").subarray(0, 3), 1, ...new Uint8Array(60)]),
  };
  const driver = new Aula04Driver(S75PRO, { main, screenCandidates: [] }, { log() {} });
  await driver.setLiveLight(Object.fromEntries(S75PRO.layout.map((k, i) => [k.code, [i, 255 - i, 7]])));
  return packets;
}
const toolkitMacros = (list) =>
  list.map((m) => ({
    steps: m.steps.map((s) => (s.type === "pause" ? { kind: "delay", ms: s.ms } : { kind: EVENTS[s.type], code: s.key ?? s.button })),
  }));

const colors = (list) => Object.fromEntries(list.map((c) => [c.key, c.color]));
const actions = (list) => Object.fromEntries(list.map((b) => [b.key, toolkitAction(b.action)]));
const all = (list, run) =>
  Promise.all(list.map(async (input) => ({ input, packets: await sent((d) => run(d, input)), frames: await framed((d) => run(d, input)) })));

const fixtures = {
  layout: S75PRO.layout.map((k) => [k.code, k.idx, k.light]),
  effects: await all(effects, (d, l) => d.setLighting(l)),
  paints: await all(paints, (d, p) => d.setUserLight(colors(p.colors), p.brightness)),
  base: await all(keymaps, (d, m) => d.setKeymap("base", actions(m))),
  fn: await all(keymaps, (d, m) => d.setKeymap("fn", actions(m))),
  macros: await all(macros, (d, m) => d.setMacros(toolkitMacros(m))),
  options: await all(options, (d, o) => d.setSettings(toolkitOptions(o))),
  clock: await all(clock, (d, t) => at(t, () => d.syncTime())),
  side: await all([true, false], (d, on) => d.setBarLight(on ? 0x20 : 0x24)),
  live: await live(),
  screen: [await screen([510]), await screen([32, 100, 333]), await screen(Array(140).fill(40))],
  readColors: hex(P.command(P.OP.USER_LIGHT_READ, 0, P.BLOCK / 64)),
  end: hex(P.command(P.OP.END)),
  battery: hex(P.dongleFrame(P.DONGLE_CMD.BATTERY, 0x01, 0)),
};
writeFileSync("crates/dev-aula/tests/toolkit.json", `${JSON.stringify(fixtures, null, 1)}\n`);
console.log("effects", fixtures.effects.length, "paints", fixtures.paints.length, "keymaps", fixtures.base.length * 2, "macros", fixtures.macros.length, "options", fixtures.options.length, "clock", fixtures.clock.length);

// Розташування клавіш - спільні дані для програми й інтерфейсу. Назви коротші, ніж у драйвера AULA.
const NAMES = {
  0x4c: "Del", 0x35: "`", 0x2a: "Backspace", 0x4a: "Home", 0x4d: "End", 0x39: "Caps", 0x2d: "-", 0x2e: "=", 0x2f: "[",
  0x30: "]", 0x31: "\\", 0x33: ";", 0x34: "'", 0x36: ",", 0x37: ".", 0x38: "/", 0xe1: "Shift", 0xe5: "Shift",
  0xe0: "Ctrl", 0xe4: "Ctrl", 0xe3: "Win", 0xe2: "Alt", 0xe6: "Alt",
};
for (let i = 1; i <= 10; i++) NAMES[0x1d + i] = String(i % 10);
const keys = S75PRO.layout.map((k) => ({
  code: k.code, name: NAMES[k.code] ?? k.name, index: k.idx, x: k.x - 97, y: k.y - 32, w: k.w, h: k.h,
}));
const lines = keys.map((k) => `    ${JSON.stringify(k)}`).join(",\n");
// Комбінації Fn, які клавіатура вже використовує сама: docs/PROTOCOLS.md.
const taken = [
  0x1e, 0x1f, 0x20, 0x35, 0x2e, 0x29, 0x1a, 0x14, 0x08, 0x15, 0x04, 0x16, 0x1d, 0x38, 0x31, 0x2b, 0xe3,
  0x52, 0x50, 0x51, 0x4f, 0xe5, 0xe6, 0xe4, 0x18, 0x0c, 0x12, 0x4a, 0x4d, 0x4c,
];
writeFileSync(
  "layouts/aula-s75-pro.json",
  `{\n  "name": "AULA S75 Pro",\n  "size": [605, 236],\n  "fnKey": 175,\n  "fnTaken": ${JSON.stringify(taken)},\n  "keys": [\n${lines}\n  ]\n}\n`,
);

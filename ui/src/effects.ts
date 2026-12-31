import type { Lighting } from "./api";
import board from "../../layouts/aula-s75-pro.json";
import type { Key } from "./i18n";

export type Rgb = [number, number, number];
export const KEYS = board.keys;
export const FN = board.fnKey;
/** Комбінації Fn, які клавіатура вже використовує сама. */
export const FN_TAKEN = new Set(board.fnTaken);

interface Effect {
  mode: number;
  name: Key;
  /** Які налаштування ефект враховує. */
  uses: { speed?: boolean; colorful?: boolean; direction?: "row" | "column" };
}
const all = { speed: true, colorful: true };
const row = { ...all, direction: "row" } as const;
/** Порядок і можливості - з AULA Toolkit (`s75pro.ts`). */
export const EFFECTS: Effect[] = [
  { mode: 1, name: "effect.static", uses: { colorful: true } },
  { mode: 2, name: "effect.singleOn", uses: all },
  { mode: 3, name: "effect.singleOff", uses: all },
  { mode: 4, name: "effect.glittering", uses: all },
  { mode: 5, name: "effect.fluttering", uses: all },
  { mode: 6, name: "effect.colourful", uses: { speed: true } },
  { mode: 7, name: "effect.breath", uses: all },
  { mode: 8, name: "effect.spectrum", uses: { speed: true } },
  { mode: 9, name: "effect.outward", uses: all },
  { mode: 10, name: "effect.scrolling", uses: { ...all, direction: "column" } },
  { mode: 11, name: "effect.rolling", uses: row },
  { mode: 12, name: "effect.rotating", uses: row },
  { mode: 13, name: "effect.explode", uses: all },
  { mode: 14, name: "effect.launch", uses: all },
  { mode: 15, name: "effect.ripples", uses: all },
  { mode: 16, name: "effect.flowing", uses: row },
  { mode: 17, name: "effect.pulsating", uses: all },
  { mode: 18, name: "effect.tilt", uses: row },
  { mode: 19, name: "effect.shuttle", uses: all },
  { mode: 0, name: "effect.off", uses: {} },
];
/** Напрями розбір прошивки (Aula_S75_Pro) описує так; web-driver - інакше. */
export const DIRECTIONS = { row: [0, 1], column: [0, 2] } as const;

const [WIDTH, HEIGHT] = board.size as [number, number];
const CELLS = KEYS.map((k) => {
  const x = (k.x + k.w / 2 - WIDTH / 2) / WIDTH;
  const y = (k.y + k.h / 2 - HEIGHT / 2) / WIDTH;
  return { x, y, row: Math.round(k.y / 40), far: Math.hypot(x, y), angle: Math.atan2(y, x) / (2 * Math.PI) };
});

const frac = (n: number) => n - Math.floor(n);
const noise = (n: number) => frac(Math.sin(n * 12.9898 + 4.1) * 43758.5453);

function hue(h: number): Rgb {
  const at = (n: number) => {
    const k = (n + frac(h) * 6) % 6;
    return Math.round(255 * (1 - Math.max(0, Math.min(k, 4 - k, 1))));
  };
  return [at(5), at(3), at(1)];
}

/**
 * Приблизний кадр ефекту в момент `t` (секунди). Рух - за описами й вимірами AULA Toolkit
 * (`effectTracker.ts`). Ефекти, що чекають натискання, "натискають" випадкові клавіші самі.
 */
export function frame(l: Lighting, t: number): (Rgb | null)[] {
  const pace = t * (0.4 + 0.35 * l.speed);
  const back = l.direction === 0 ? -1 : 1;
  const effect = EFFECTS.find((e) => e.mode === l.mode);
  const shift = effect?.uses.direction ? back * pace * 0.35 : -pace * 0.35;
  const colorful = l.colorful || !effect?.uses.colorful;
  const step = Math.floor(pace);
  const age = frac(pace);
  const pressed = CELLS[Math.floor(noise(step) * CELLS.length)]!;
  return CELLS.map((c, i) => {
    const away = Math.hypot(c.x - pressed.x, c.y - pressed.y);
    // Відтінок для райдужного варіанта й видимість клавіші від 0 до 1.
    const [h, on]: [number, number] = (() => {
      const own = noise(i + 1);
      switch (l.mode) {
        case 0:
          return [0, 0];
        case 1:
          return [c.x + c.y, 1];
        case 2:
          return [own, c === pressed ? 1 - age : 0];
        case 3:
          return [own, c === pressed ? age : 1];
        case 4:
          return [own, noise(i + Math.floor(pace + own) * 91) < 0.92 ? 1 : 0.1];
        case 5:
          return [own, noise(i + Math.floor(pace * 2 + own) * 91) < 0.4 ? 1 : 0];
        case 6:
          return [c.y * 3 + own * 0.3 - pace * 0.3, 1];
        case 7:
          return [step * 0.17, Math.sin(Math.PI * age) ** 2];
        case 8:
          return [pace * 0.1, 1];
        case 9:
          return [c.far * 1.6 - pace * 0.35, wave(c.far * 1.6 - pace * 0.35, l.colorful)];
        case 10:
          return [c.y * 1.5 + shift, wave(c.y * 1.5 + shift, l.colorful)];
        case 12:
          return [c.angle + shift, wave(c.angle + shift, l.colorful)];
        case 13:
          return [away, away < age * 1.2 && away > age * 1.2 - 0.35 ? 1 : 0];
        case 14:
          return [c.x, c.row === pressed.row && Math.abs(c.x - pressed.x) < age && age < 0.9 ? 1 - age : 0];
        case 15:
          return [away * 2, Math.abs(away - age * 1.1) < 0.07 ? 1 - age * 0.6 : 0];
        case 16:
          return [c.row / 6, frac(c.x + noise(c.row) + shift) > 0.86 ? 1 : 0];
        case 17:
          return [own, Math.sin(Math.PI * 2 * (pace * 0.6 + own)) > -0.3 ? 1 : 0];
        case 18:
          return [own, frac((c.x + c.y) * 2 + shift) < 0.53 ? 1 : 0];
        case 19: {
          const at = c.x + (c.row % 2 ? 1 : -1) * pace * 0.35 + c.row * 0.3;
          return [at, wave(at, l.colorful)];
        }
        default:
          return [c.x + shift, wave(c.x + shift, l.colorful)];
      }
    })();
    const strength = on * (l.brightness / 5);
    if (strength < 0.04) return null;
    return (colorful ? hue(h) : l.color).map((v) => Math.round(v * strength)) as Rgb;
  });
}

/** Одним кольором рух видно лише за яскравістю. */
const wave = (at: number, colorful: boolean) => (colorful ? 1 : 0.15 + 0.85 * (0.5 + 0.5 * Math.cos(2 * Math.PI * at)));

export const css = ([r, g, b]: Rgb) => `#${[r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("")}`;
export const fromCss = (text: string) => [1, 3, 5].map((i) => parseInt(text.slice(i, i + 2), 16)) as Rgb;
/** Колір напису, який видно на клавіші такого кольору. */
export const ink = ([r, g, b]: Rgb) => (r * 0.3 + g * 0.59 + b * 0.11 > 125 ? "#101214" : "#ffffff");

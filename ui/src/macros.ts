import type { Macro, MacroStep } from "./api";

// Межі повторюють crates/hub-core/src/macros.rs.
export const MEMORY = 3008;
export const MAX_REPEAT = 200;
export const MIN_PAUSE = 10;
export const MAX_PAUSE = 65535;
const TABLE = 400;
const HEAD = 8;
const STEP = 4;
const MAX_MACROS = 100;
/** Пауза між натисканнями, коли справжні паузи не записуємо. */
const EVEN = 30;

export const EMPTY: Macro = { name: "", steps: [], repeat: 1 };

/** Скільки пам'яті клавіатури займуть усі макроси: повтори лягають у неї розгорнутими. */
export const bytes = (all: Macro[]) => TABLE + all.reduce((sum, m) => sum + (m.steps.length ? HEAD + m.steps.length * m.repeat * STEP : 0), 0);

/** Порожні місця в кінці нічого не означають, а посередині тримають номери решти. */
export function trim(all: Macro[]): Macro[] {
  const last = all.findLastIndex((m) => m.steps.length > 0);
  return all.slice(0, last + 1).map((m) => (m.steps.length ? m : EMPTY));
}

/** Перше вільне місце. `null` - усі зайняті. */
export function freeSlot(all: Macro[]): number | null {
  const at = all.findIndex((m) => m.steps.length === 0);
  const slot = at < 0 ? all.length : at;
  return slot < MAX_MACROS ? slot : null;
}

/** Що натиснуто чи відпущено цим кроком. */
const held = (s: MacroStep) => (s.type === "down" || s.type === "up" ? `k${s.key}` : s.type === "press" || s.type === "release" ? `m${s.button}` : null);
const isDown = (s: MacroStep) => s.type === "down" || s.type === "press";

/** Кожне натискання відпущено, і нічого не натиснуто двічі: інакше клавіша лишилася б натиснутою. */
export function isSound(steps: MacroStep[]): boolean {
  const now = new Set<string>();
  for (const s of steps) {
    if (s.type === "other" || (s.type === "pause" && !(Number.isInteger(s.ms) && s.ms >= MIN_PAUSE && s.ms <= MAX_PAUSE))) return false;
    const what = held(s);
    if (what === null) continue;
    if (isDown(s) === now.has(what)) return false;
    if (isDown(s)) now.add(what);
    else now.delete(what);
  }
  return now.size === 0;
}

/** Місце кроку, який відпускає те, що натиснув цей, або навпаки. */
export function pairOf(steps: MacroStep[], at: number): number | null {
  const step = steps[at]!;
  const what = held(step);
  if (what === null) return null;
  const same = steps.flatMap((s, i) => (held(s) === what ? [i] : []));
  const place = same.indexOf(at);
  return same[isDown(step) ? place + 1 : place - 1] ?? null;
}

/** Крок разом із парою: відпускання без натискання нічого не варте. */
export function remove(steps: MacroStep[], at: number): MacroStep[] {
  const pair = pairOf(steps, at);
  return steps.filter((_, i) => i !== at && i !== pair);
}

export function replaceKey(steps: MacroStep[], at: number, key: number): MacroStep[] {
  const pair = pairOf(steps, at);
  return steps.map((s, i) => ((i === at || i === pair) && (s.type === "down" || s.type === "up") ? { ...s, key } : s));
}

/** `null`, якщо після цього щось лишилося б натиснутим. */
export function move(steps: MacroStep[], at: number, by: -1 | 1): MacroStep[] | null {
  const next = [...steps];
  const [a, b] = [next[at], next[at + by]];
  if (!a || !b) return null;
  [next[at], next[at + by]] = [b, a];
  return isSound(next) ? next : null;
}

/** Одне натискання чи відпускання під час запису. */
export interface Press {
  key: number;
  down: boolean;
  /** Мілісекунди. */
  at: number;
}

/** Кроки із записаного. Зайві відпускання зникають, а те, що лишилося натиснутим, відпускаємо. */
export function fromPresses(all: Press[], realPauses: boolean): MacroStep[] {
  const steps: MacroStep[] = [];
  const now = new Set<number>();
  let last: number | null = null;
  const add = (s: MacroStep, at: number | null) => {
    if (last !== null) {
      const ms = realPauses && at !== null ? Math.min(MAX_PAUSE, Math.round((at - last) / 10) * 10) : EVEN;
      if (ms >= MIN_PAUSE) steps.push({ type: "pause", ms });
    }
    steps.push(s);
    last = at ?? last;
  };
  for (const { key, down, at } of all) {
    if (down === now.has(key)) continue;
    if (down) now.add(key);
    else now.delete(key);
    add({ type: down ? "down" : "up", key }, at);
  }
  for (const key of [...now].reverse()) add({ type: "up", key }, null);
  return steps;
}

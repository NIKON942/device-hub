import type { KeyAction, KeyBind, KeyboardDetails, KeyboardOptions, Lighting, Macro, MacroStep, Paint } from "./api";
import { FN, KEYS } from "./effects";
import { bytes, isSound, MAX_REPEAT, MEMORY } from "./macros";

const FORMAT = "device-hub-keyboard";
const VERSION = 1;

/** Те, що програма вміє прочитати з клавіатури й записати назад. */
export interface Backup {
  lighting: Lighting | null;
  paint: Paint | null;
  base: KeyBind[] | null;
  fnLayer: KeyBind[] | null;
  macros: Macro[] | null;
  options: KeyboardOptions | null;
}
type Part = keyof Backup;

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

const partsOf = (d: KeyboardDetails): Backup => ({
  // Разом вони не світять: зберігаємо ефект, лише коли ввімкнено його, щоб після імпорту було те саме.
  lighting: d.glow === "paint" ? null : d.effect,
  paint: d.paint,
  base: d.base,
  fnLayer: d.fnLayer,
  macros: d.macros,
  // Параметри, яких ще не записували, - це заводські.
  options: d.options?.sleep === 255 && d.options.response === 255 ? null : d.options,
});

/** Частину, якої програма потім не прийме, не пишемо: через неї не відкрився б увесь файл. */
export function exported(d: KeyboardDetails): string {
  const parts = Object.entries(partsOf(d)).map(([part, value]) => [part, value !== null && CHECKS[part as Part](value) ? value : null]);
  return JSON.stringify({ format: FORMAT, version: VERSION, ...Object.fromEntries(parts) }, null, 2);
}

/** Скільки дій, макросів і частин після скидання не повернути навіть із файлу: таких програма не записує. */
export function lost(d: KeyboardDetails): number {
  const odd = [...(d.base ?? []), ...(d.fnLayer ?? [])].filter((b) => b.action.type === "other").length;
  const broken = (d.macros ?? []).filter((m) => m.steps.length > 0 && !isSound(m.steps)).length;
  const left = Object.entries(partsOf(d)).filter(([part, value]) => value !== null && !CHECKS[part as Part](value)).length;
  return odd + broken + left;
}

/** Що з файлу ще треба застосувати, щоб клавіатура стала такою, як у ньому. */
export function pending(file: Backup, d: KeyboardDetails): Part[] {
  const now = { ...d, lighting: d.glow === "effect" ? d.effect : null, paint: file.lighting || d.glow === "paint" ? d.paint : null };
  const parts = (Object.keys(CHECKS) as Part[]).filter((part) => file[part] !== null && !same(file[part], now[part]));
  // Записані кольори самі вмикаються, тож ефект після них треба повернути.
  return parts.includes("paint") && file.lighting && !parts.includes("lighting") ? [...parts, "lighting"] : parts;
}

type Fields = Record<string, unknown>;
const isObject = (v: unknown): v is Fields => typeof v === "object" && v !== null && !Array.isArray(v);
const isNumber = (v: unknown, min: number, max: number): v is number => Number.isInteger(v) && (v as number) >= min && (v as number) <= max;
const PAINTED = new Set(KEYS.map((k) => k.code));
const isKey = (v: unknown) => PAINTED.has(v as number) && v !== FN;
const isByte = (v: unknown) => isNumber(v, 0, 255);
const isBytes = (v: unknown, length: number) => Array.isArray(v) && v.length === length && v.every(isByte);
const isList = <T>(v: unknown, good: (x: Fields) => boolean): v is T[] => Array.isArray(v) && v.every((x) => isObject(x) && good(x));

const CLICKS = ["left", "right", "middle", "double", "back", "forward", "scrollUp", "scrollDown"];
const isAction = (a: unknown): a is KeyAction => {
  if (!isObject(a)) return false;
  switch (a.type) {
    case "disabled":
      return true;
    case "key":
      return isByte(a.modifiers) && isByte(a.usage) && a.modifiers + a.usage > 0;
    case "media":
      return isNumber(a.usage, 1, 0xffff);
    case "mouse":
      return CLICKS.includes(a.click as string);
    case "macro":
      return isNumber(a.index, 0, 99);
    default:
      return a.type === "other" && isBytes(a.raw, 4);
  }
};
const isStep = (s: Fields): boolean => {
  switch (s.type) {
    case "down":
    case "up":
      return isByte(s.key);
    case "press":
    case "release":
      return isByte(s.button);
    case "pause":
      return isNumber(s.ms, 0, 0xffff);
    default:
      return s.type === "other" && isBytes(s.raw, 4);
  }
};
const isOnce = (list: { key?: unknown }[]) => new Set(list.map((x) => x.key)).size === list.length;
const isLayer = (v: unknown) => isList<KeyBind>(v, (b) => isKey(b.key) && isAction(b.action)) && isOnce(v);
const CHECKS: Record<Part, (v: unknown) => boolean> = {
  lighting: (v) =>
    isObject(v) && isNumber(v.mode, 0, 19) && isBytes(v.color, 3) && typeof v.colorful === "boolean" && isNumber(v.brightness, 0, 5) && isNumber(v.speed, 0, 5) && isNumber(v.direction, 0, 3),
  paint: (v) => isObject(v) && isNumber(v.brightness, 0, 5) && isList<KeyBind>(v.colors, (c) => PAINTED.has(c.key as number) && isBytes(c.color, 3)) && isOnce(v.colors),
  base: isLayer,
  fnLayer: isLayer,
  macros: (v) =>
    isList<Fields>(v, (m) => typeof m.name === "string" && isNumber(m.repeat, 1, MAX_REPEAT) && isList<MacroStep>(m.steps, isStep)) && v.length <= 100 && bytes(v as unknown as Macro[]) <= MEMORY,
  options: (v) => isObject(v) && (v.lockWindows === null || typeof v.lockWindows === "boolean") && typeof v.lockAltF4 === "boolean" && isNumber(v.sleep, 0, 3) && isNumber(v.response, 1, 5),
};

/** `null`, якщо це не наш файл або якась частина в ньому зіпсована: половину чужих даних не беремо. */
export function imported(text: string): Backup | null {
  let file: unknown;
  try {
    file = JSON.parse(text);
  } catch {
    return null;
  }
  if (!isObject(file) || file.format !== FORMAT || file.version !== VERSION) return null;
  const parts = Object.entries(CHECKS).map(([part, good]) => [part, file[part] ?? null, file[part] == null || good(file[part])] as const);
  return parts.every(([, , good]) => good) ? (Object.fromEntries(parts.map(([part, value]) => [part, value])) as unknown as Backup) : null;
}


/**
 * Прибирає те, чого програма не запише: незрозумілі дії та макроси дозволено лише лишати на місці,
 * де вони вже є. `skipped` - скільки такого було.
 */
export function fitting(file: Backup, d: KeyboardDetails): { backup: Backup; skipped: number } {
  let skipped = 0;
  const macros =
    file.macros?.map((m, i) => {
      if (isSound(m.steps) || same([m.steps, m.repeat], [d.macros?.[i]?.steps, d.macros?.[i]?.repeat])) return m;
      skipped++;
      return { name: "", steps: [], repeat: 1 };
    }) ?? null;
  const layer = (binds: KeyBind[] | null, now: KeyBind[] | null) =>
    binds?.filter(({ key, action }) => {
      const kept = now?.some((b) => b.key === key && b.action.type === "other" && action.type === "other" && same(b.action.raw, action.raw));
      // Дія з макросом має сенс лише разом із самим макросом.
      const good = action.type === "macro" ? !!(macros ?? d.macros)?.[action.index]?.steps.length : action.type !== "other" || kept;
      if (!good) skipped++;
      return good;
    }) ?? null;
  return { backup: { ...file, macros, base: layer(file.base, d.base), fnLayer: layer(file.fnLayer, d.fnLayer) }, skipped };
}

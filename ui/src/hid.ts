import type { Combo } from "./api";

// Коди клавіш HID (розділ Keyboard/Keypad таблиць USB-IF) за KeyboardEvent.code: він не залежить
// від розкладки, тому комбінація однакова в українській та англійській.
const USAGES: Record<string, [usage: number, name: string]> = {
  Enter: [0x28, "Enter"],
  Escape: [0x29, "Esc"],
  Backspace: [0x2a, "Backspace"],
  Tab: [0x2b, "Tab"],
  Space: [0x2c, "Space"],
  Minus: [0x2d, "-"],
  Equal: [0x2e, "="],
  BracketLeft: [0x2f, "["],
  BracketRight: [0x30, "]"],
  Backslash: [0x31, "\\"],
  Semicolon: [0x33, ";"],
  Quote: [0x34, "'"],
  Backquote: [0x35, "`"],
  Comma: [0x36, ","],
  Period: [0x37, "."],
  Slash: [0x38, "/"],
  CapsLock: [0x39, "Caps Lock"],
  PrintScreen: [0x46, "Print Screen"],
  ScrollLock: [0x47, "Scroll Lock"],
  Pause: [0x48, "Pause"],
  Insert: [0x49, "Insert"],
  Home: [0x4a, "Home"],
  PageUp: [0x4b, "Page Up"],
  Delete: [0x4c, "Delete"],
  End: [0x4d, "End"],
  PageDown: [0x4e, "Page Down"],
  ArrowRight: [0x4f, "Right"],
  ArrowLeft: [0x50, "Left"],
  ArrowDown: [0x51, "Down"],
  ArrowUp: [0x52, "Up"],
};
for (let i = 0; i < 26; i++) {
  const letter = String.fromCharCode(65 + i);
  USAGES[`Key${letter}`] = [0x04 + i, letter];
}
for (let i = 1; i <= 10; i++) USAGES[`Digit${i % 10}`] = [0x1d + i, String(i % 10)];
for (let i = 1; i <= 24; i++) USAGES[`F${i}`] = [i <= 12 ? 0x39 + i : 0x5b + i, `F${i}`];

const NAMES = new Map(Object.values(USAGES));
/** Самі модифікатори: у комбінації вони біти, а в макросі - звичайні клавіші. */
const SINGLE: Record<string, [usage: number, name: string]> = {
  ControlLeft: [0xe0, "Ctrl"],
  ShiftLeft: [0xe1, "Shift"],
  AltLeft: [0xe2, "Alt"],
  MetaLeft: [0xe3, "Win"],
  ControlRight: [0xe4, "Right Ctrl"],
  ShiftRight: [0xe5, "Right Shift"],
  AltRight: [0xe6, "Right Alt"],
  MetaRight: [0xe7, "Right Win"],
};
const ALL_NAMES = new Map([...Object.values(USAGES), ...Object.values(SINGLE)]);

/** Код клавіші, також і самого модифікатора. */
export const usageOf = (code: string): number | undefined => (USAGES[code] ?? SINGLE[code])?.[0];
export const usageName = (usage: number): string => ALL_NAMES.get(usage) ?? hex(usage);
export const KEY_USAGES = [...ALL_NAMES.keys()].sort((a, b) => a - b);
const MODIFIERS: [bits: number, name: string][] = [
  [0x11, "Ctrl"],
  [0x22, "Shift"],
  [0x44, "Alt"],
  [0x88, "Win"],
];

type Press = Pick<KeyboardEvent, "code" | "ctrlKey" | "shiftKey" | "altKey" | "metaKey">;

/** `null`, доки натиснуто лише модифікатори або клавішу, якої немає в таблиці. */
export function combo(e: Press): Combo | null {
  const usage = USAGES[e.code]?.[0];
  if (usage === undefined) return null;
  return { modifiers: +e.ctrlKey | (+e.shiftKey << 1) | (+e.altKey << 2) | (+e.metaKey << 3), usage };
}

/** Назви клавіш англійською, як на самій клавіатурі. `unknown` - підпис для коду без назви. */
export function comboName({ modifiers, usage }: Combo, unknown: (code: string) => string): string {
  const names = MODIFIERS.filter(([bits]) => modifiers & bits).map(([, name]) => name);
  if (usage) names.push(NAMES.get(usage) ?? unknown(hex(usage)));
  return names.join(" + ");
}

/** Чи дозволить програма таку гарячу клавішу: те саме правило, що й `Hotkey::virtual_key` у Rust. */
export function fitsHotkey({ modifiers, usage }: Combo): boolean {
  const extra = usage >= 0x68 && usage <= 0x73;
  const plain = (usage >= 0x04 && usage <= 0x27) || (usage >= 0x3a && usage <= 0x45);
  return extra || (plain && (modifiers & 0x0d) !== 0);
}

export const hex = (n: number) => n.toString(16).toUpperCase().padStart(2, "0");

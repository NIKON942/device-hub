import type { ButtonAction, ButtonState, Helper, Settings } from "./api";
import { EMPTY, isSound, MAX_REPEAT } from "./macros";

const F13 = 0x68;
const F24 = 0x73;
export const NO_MACRO = EMPTY;
export const MAX_STEPS = 1000;

const isF = (key: number) => key >= F13 && key <= F24;

/** Клавіша, яку ще ніхто не вживає: ні інші дії, ні гарячі клавіші, ні кнопки самої миші. */
export function freeKey({ helpers, hotkeys }: Pick<Settings, "helpers" | "hotkeys">, buttons: ButtonState[], busy: number[] = []): number | null {
  const taken = new Set([
    ...busy,
    ...helpers.list.map((h) => h.key),
    ...[hotkeys.connect, hotkeys.noise].map((k) => k?.usage),
    ...buttons.map((b) => (b.action.type === "key" ? b.action.usage : undefined)),
  ]);
  for (let key = F24; key >= F13; key--) if (!taken.has(key)) return key;
  return null;
}

export const isHelpers = (a: ButtonAction, h: Helper) => a.type === "key" && a.modifiers === 0 && a.usage === h.key;

/** Ті самі умови, що й у `Helper::is_good`. */
export function goodHelper({ action }: Helper): boolean {
  if (action.type === "launch") return /^[a-z]:\\./i.test(action.path);
  const { steps, repeat } = action.macro;
  // F13-F24 у макросі запускала б його знову.
  return steps.length > 0 && steps.length <= MAX_STEPS && isSound(steps) && Number.isInteger(repeat) && repeat >= 1 && repeat <= MAX_REPEAT && !steps.some((s) => "key" in s && isF(s.key));
}

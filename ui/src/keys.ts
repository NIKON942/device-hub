/** Керування вікном із клавіатури. Стрілки лише переводять фокус: натискає завжди власник, бо кнопка може писати в пристрій. */
import { useEffect, useRef } from "react";

const GROUP = "nav, [role=tablist], [role=group]";
const CONTROL = "button, select, input, [role=button]";

export type Box = Pick<DOMRect, "left" | "right" | "top" | "bottom">;
export type Arrow = "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown";

/** Куди піти стрілкою: найближчий сусід на екрані, а якщо групу складено в один ряд чи стовпчик - наступний за порядком. */
export function neighbour(boxes: Box[], from: number, key: Arrow): number | null {
  const me = boxes[from]!;
  const upright = key === "ArrowUp" || key === "ArrowDown";
  const back = key === "ArrowUp" || key === "ArrowLeft";
  // Далі "вздовж" - напрям стрілки, "впоперек" - другий.
  const line = (b: Box) => {
    const [start, end] = upright ? [b.top, b.bottom] : [b.left, b.right];
    const [low, high] = upright ? [b.left, b.right] : [b.top, b.bottom];
    return back ? { start: -end, end: -start, low, high } : { start, end, low, high };
  };
  const a = line(me);
  let best: number | null = null;
  let least = Infinity;
  boxes.forEach((box, i) => {
    const b = line(box);
    const gap = Math.max(b.low - a.high, a.low - b.high, 0);
    const beside = Math.min(a.high, b.high) > Math.max(a.low, b.low);
    if (i === from || b.start <= a.start || b.start < a.end - 1 || (!upright && !beside)) return;
    const cost = b.start - a.end + gap * 3 + Math.abs(b.low + b.high - a.low - a.high) / 20;
    if (cost < least) [best, least] = [i, cost];
  });
  if (best !== null) return best;
  // На краю сітки вгору чи вниз іти нікуди.
  if (upright && boxes.some((b) => b.top !== me.top)) return null;
  const next = from + (back ? -1 : 1);
  return next in boxes ? next : null;
}

const usable = (root: ParentNode) =>
  [...root.querySelectorAll<HTMLElement | SVGElement>(CONTROL)].filter((x) => !x.matches(":disabled") && !x.closest("[inert]"));

function insideGroup(e: KeyboardEvent): boolean {
  const target = e.target as Element;
  // У списку й повзунку стрілки вже мають свою роботу.
  if (!(target instanceof Element) || target.matches("select, input:not([type=color])")) return false;
  const group = target.closest(GROUP);
  if (!group) return false;
  const all = usable(group);
  const from = all.findIndex((x) => x === target);
  if (from < 0) return false;
  const to =
    e.key === "Home" ? 0 : e.key === "End" ? all.length - 1 : e.key.startsWith("Arrow") ? neighbour(all.map((x) => x.getBoundingClientRect()), from, e.key as Arrow) : undefined;
  if (to === undefined) return false;
  if (to !== null) all[to]!.focus();
  return true;
}

function nextTab(back: boolean): boolean {
  const all = usable(document).filter((x) => x.matches("[role=tab]"));
  if (!all.length) return false;
  const now = all.findIndex((x) => x.getAttribute("aria-selected") === "true");
  const next = all[(now + (back ? all.length - 1 : 1)) % all.length] as HTMLElement;
  next.click();
  next.focus();
  return true;
}

/** Перше керування сусіднього рядка налаштувань. */
function nextRow(back: boolean): boolean {
  const rows = [...document.querySelectorAll(".page .row")].map((r) => usable(r)[0]).filter((x) => x !== undefined);
  const active = document.activeElement;
  const row = active?.closest(".row");
  const passed = (x: Element) => {
    if (row?.contains(x)) return false;
    const after = !!active && !!(active.compareDocumentPosition(x) & Node.DOCUMENT_POSITION_FOLLOWING);
    return after !== back;
  };
  // Коли фокусу ніде немає, починаємо з першого.
  const found = !active || active === document.body ? rows[0] : back ? rows.findLast(passed) : rows.find(passed);
  found?.focus();
  return rows.length > 0;
}

/** `page` відкриває сторінку за номером і каже, чи є така. */
export function useKeys(page: (index: number) => boolean) {
  const open = useRef(page);
  useEffect(() => {
    open.current = page;
  });
  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      // Поле, що чекає на комбінацію, забирає клавіші собі.
      if (e.defaultPrevented || e.altKey || e.metaKey) return;
      const digit = /^Digit([1-9])$/.exec(e.code)?.[1];
      const done = !e.ctrlKey
        ? !e.shiftKey && insideGroup(e)
        : e.key === "Tab"
          ? nextTab(e.shiftKey)
          : e.shiftKey
            ? false
            : e.key === "ArrowDown" || e.key === "ArrowUp"
              ? nextRow(e.key === "ArrowUp")
              : digit !== undefined && open.current(Number(digit) - 1);
      if (done) e.preventDefault();
    };
    window.addEventListener("keydown", press);
    return () => window.removeEventListener("keydown", press);
  }, []);
}

import { useEffect, useRef, useState } from "react";
import type { Lighting } from "../api";
import { css, frame, ink, KEYS, type Rgb } from "../effects";
import huntsman from "../../../layouts/razer-huntsman-mini.json";
import { useText } from "../i18n";

export interface Board {
  keys: { code: number; name: string; x: number; y: number; w: number; h: number }[];
  /** Корпус разом із полями. */
  body: [number, number];
  /** Кругле коліщатко праворуч угорі. */
  wheel?: boolean;
}
const S75: Board = { keys: KEYS, body: [644, 264], wheel: true };
export const HUNTSMAN: Board = { keys: huntsman.keys, body: [huntsman.size[0]! + 26, huntsman.size[1]! + 26] };

interface Props {
  board?: Board;
  /** Ефект, який показувати в русі. */
  effect?: Lighting;
  /** Кольори клавіш за HID usage. */
  colors?: Map<number, Rgb>;
  /** Кольори щойно прочитано з клавіатури: між читаннями вони переходять плавно. */
  smooth?: boolean;
  /** Клавіші, які можна натиснути на рисунку. */
  keys?: { label(name: string): string; press(code: number): void; selected?: number; marked?: Set<number>; off?: number; paint?: boolean };
}

const FRAME = 50;

/** Без ефекту й кольорів клавіші просто сірі: що світиться насправді, клавіатура не каже. */
export function KeyboardPicture({ board: look = S75, effect, colors, smooth, keys }: Props) {
  const { t } = useText();
  const board = useRef<SVGGElement>(null);
  /** Клавіша, на яку веде Tab. Між клавішами ходять стрілками, інакше їх довелося б пройти всі. */
  const [at, setAt] = useState<number>();
  const open = [at, keys?.selected].find((code) => code !== undefined && code !== keys?.off) ?? look.keys.find((k) => k.code !== keys?.off)?.code;
  useEffect(() => {
    const show = (time: number) => {
      const now = effect ? frame(effect, time) : look.keys.map((k) => colors?.get(k.code) ?? null);
      now.forEach((color, i) => {
        const [cap, name] = board.current!.children[i]!.children as unknown as [SVGElement, SVGElement];
        cap.style.fill = color ? css(color) : "";
        name.style.fill = color ? ink(color) : "";
      });
    };
    // Кадр, у якому видно й ефекти, що починаються з темряви.
    show(1.4);
    if (!effect || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const start = performance.now();
    const timer = setInterval(() => !document.hidden && show((performance.now() - start) / 1000), FRAME);
    return () => clearInterval(timer);
  }, [look, effect, colors]);
  return (
    <svg
      className={keys ? "board pick" : "board"}
      // Клавіші всіх клавіатур однакового розміру.
      width={Math.round((570 * (look.body[0] + 2)) / 646)}
      viewBox={`-14 -14 ${look.body[0] + 2} ${look.body[1] + 2}`}
      role={keys ? "group" : "img"}
      aria-label={t("keyboard.picture")}
    >
      <rect className="body" x="-13" y="-13" width={look.body[0]} height={look.body[1]} rx="12" />
      {look.wheel && <circle className="zone" cx="590" cy="15" r="16" />}
      <g ref={board} className={smooth ? "smooth" : undefined}>
        {look.keys.map(({ code, name, x, y, w, h }) => {
          const press = keys && code !== keys.off ? () => keys.press(code) : undefined;
          return (
            <g
              key={code}
              className={keys?.marked?.has(code) ? "marked" : undefined}
              {...(press && {
                role: "button",
                tabIndex: code === open ? 0 : -1,
                onFocus: () => setAt(code),
                "aria-label": keys!.label(name),
                "aria-pressed": keys!.selected === code,
                onPointerDown: press,
                // Пензлем можна вести, не відпускаючи кнопки.
                onPointerEnter: (e: React.PointerEvent) => keys!.paint && e.buttons === 1 && press(),
                onKeyDown: (e: React.KeyboardEvent) => {
                  if (e.key !== "Enter" && e.key !== " ") return;
                  e.preventDefault();
                  press();
                },
              })}
            >
              <rect className="zone" x={x} y={y} width={w} height={h} rx="5" />
              <text className={name.length > 3 && w < 40 ? "legend long" : "legend"} x={x + w / 2} y={y + 19.5}>
                {name}
              </text>
              {keys?.marked?.has(code) && <circle className="dot" cx={x + w - 5} cy={y + 5} r="2.5" />}
            </g>
          );
        })}
      </g>
    </svg>
  );
}

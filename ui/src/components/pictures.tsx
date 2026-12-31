import type { ReactNode } from "react";
import deathAdderV2X from "../../../layouts/razer-deathadder-v2-x-hyperspeed.json";
import type { MouseButton } from "../api";
import { useText } from "../i18n";

/** Ширина рисунка разом із підписами. */
const FRAME = 680;

const MICE: MouseLayout[] = [deathAdderV2X as unknown as MouseLayout];

/** Розташування кнопок миші: лише дані, файл у `layouts/`. */
export interface MouseLayout {
  ids: string[];
  size: [number, number];
  body: string;
  /** `point` - куди веде виноска, у координатах рисунка; `side` і `top` - де підпис. */
  buttons: Record<MouseButton, { shape: string; point: [number, number] } & Pick<Callout, "side" | "top">>;
}

export const mouseLayout = (id: string | null): MouseLayout => MICE.find((m) => id && m.ids.includes(id)) ?? MICE[0]!;

const MOUSE_WIDTH = 160;

/** Точка рисунка миші в пікселях рамки `Drawing`. */
export function onMouse({ size }: MouseLayout, [x, y]: [number, number]): [number, number] {
  const scale = MOUSE_WIDTH / size[0];
  return [(FRAME - MOUSE_WIDTH) / 2 + x * scale, y * scale];
}

export function MousePicture({ layout, buttons }: { layout: MouseLayout; buttons: MouseButton[] }) {
  const { t } = useText();
  // Поки кнопок не прочитано, показуємо звичайні.
  const shown = buttons.length ? buttons : (Object.keys(layout.buttons) as MouseButton[]);
  return (
    <svg width={MOUSE_WIDTH} viewBox={`0 0 ${layout.size.join(" ")}`} role="img" aria-label={t("mouse.picture")}>
      <path className="body" d={layout.body} />
      <g className="zone">
        {shown.map((b) => (
          <path key={b} d={layout.buttons[b].shape} />
        ))}
      </g>
    </svg>
  );
}

export function BudsPicture() {
  const { t } = useText();
  return (
    <svg width="216" viewBox="0 0 200 150" role="img" aria-label={t("buds.picture")}>
      <g className="body">
        <path d="M84 62c0 10-6 16-14 18l-4 50c0 7-15 7-15 0V82C36 80 26 68 26 52c0-17 13-29 29-29s29 14 29 39z" />
        <path d="M116 62c0 10 6 16 14 18l4 50c0 7 15 7 15 0V82c15-2 25-14 25-30 0-17-13-29-29-29s-29 14-29 39z" />
      </g>
      <g className="zone">
        <ellipse cx="72" cy="50" rx="9" ry="13" />
        <ellipse cx="128" cy="50" rx="9" ry="13" />
      </g>
    </svg>
  );
}

export interface Callout {
  side: "left" | "right";
  /** Верх підпису та точка на рисунку, у пікселях рамки. */
  top: number;
  point: [number, number];
  label: string;
  children: ReactNode;
}

/** Рисунок пристрою по центру та виноски до його деталей. */
export function Drawing({ picture, height, callouts = [] }: { picture: ReactNode; height?: number; callouts?: Callout[] }) {
  return (
    <div className="draw" style={{ width: FRAME, height }}>
      {picture}
      <svg className="lead" width={FRAME} height="100%" aria-hidden="true">
        {callouts.map(({ side, top, point: [x, y] }) => (
          <g key={`${side}-${top}`}>
            <path fill="none" d={`M${side === "right" ? 490 : 190} ${top + 28}H${side === "right" ? 470 : 210}L${x} ${y}`} />
            <circle cx={x} cy={y} r="2.5" />
          </g>
        ))}
      </svg>
      {callouts.map((c) => (
        <div key={c.label} className="call" style={{ top: c.top, [c.side]: 0, textAlign: c.side === "left" ? "right" : "left" }}>
          <span>{c.label}</span>
          {c.children}
        </div>
      ))}
    </div>
  );
}

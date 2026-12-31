import type { ReactNode } from "react";
import { useText } from "../i18n";
import { KEYS } from "./keys";

export function MousePicture() {
  const { t } = useText();
  return (
    <svg width="160" viewBox="0 0 200 330" role="img" aria-label={t("mouse.picture")}>
      <path
        className="body"
        d="M100 12C58 12 32 30 29 70c-2 26-6 60-6 86 0 30 4 52 4 80 0 52 32 84 73 84s73-32 73-84c0-28 4-50 4-80 0-26-4-60-6-86-3-40-29-58-71-58z"
      />
      <g className="zone">
        <path d="M97 14C62 14 38 30 34 66l-4 66c22 8 44 10 58 8V62c0-6 4-10 9-10z" />
        <path d="M103 14c35 0 59 16 63 52l4 66c-22 8-44 10-58 8V62c0-6-4-10-9-10z" />
        <rect x="92" y="56" width="16" height="36" rx="8" />
        <rect x="93" y="102" width="14" height="16" rx="3" />
        <rect x="93" y="122" width="14" height="16" rx="3" />
        <path d="M25 146c5-2 9 0 9 5l-1 32c0 4-8 5-10 1-2-10-1-28 2-38z" />
        <path d="M22 194c3-3 10-2 11 2l3 32c0 5-7 6-10 2-4-9-6-26-4-36z" />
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

/** Без кольорів: підсвітку клавіатура не повідомляє, доки програма її не записала. */
export function KeyboardPicture() {
  const { t } = useText();
  return (
    <svg width="474" viewBox="-14 -14 646 266" role="img" aria-label={t("keyboard.picture")}>
      <rect className="body" x="-13" y="-13" width="644" height="264" rx="12" />
      <circle className="zone" cx="590" cy="15" r="16" />
      {KEYS.map(([name, x, y, w, h]) => (
        <g key={`${x}-${y}`}>
          <rect className="zone" x={x} y={y} width={w} height={h} rx="5" />
          <text className="legend" x={x + w / 2} y={y + 19.5}>
            {name}
          </text>
        </g>
      ))}
    </svg>
  );
}

export interface Callout {
  side: "left" | "right";
  /** Верх підпису та точка на рисунку, у пікселях рисунка завширшки 680. */
  top: number;
  point: [number, number];
  label: string;
  children: ReactNode;
}

/** Рисунок пристрою по центру та виноски до його деталей. */
export function Drawing({ picture, height, callouts = [] }: { picture: ReactNode; height?: number; callouts?: Callout[] }) {
  return (
    <div className="draw" style={{ height }}>
      {picture}
      <svg className="lead" width="680" height="100%" aria-hidden="true">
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

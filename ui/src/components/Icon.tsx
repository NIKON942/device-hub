import type { ReactNode } from "react";

// Лінійні значки 20x20 (docs/DESIGN.md). Мишу, навушники та "home" повторює app/src/shell/canvas.rs.
const PATHS = {
  mouse: (
    <>
      <rect x="5.5" y="2.5" width="9" height="15" rx="4.5" />
      <path d="M10 5.5v3" />
    </>
  ),
  buds: (
    <path d="M8.5 9.5V6a3 3 0 1 0-3 3H6v6.2a1.2 1.2 0 0 0 2.5 0V9.5M11.5 9.5V6a3 3 0 1 1 3 3H14v6.2a1.2 1.2 0 0 1-2.5 0V9.5" />
  ),
  keyboard: (
    <>
      <rect x="1.8" y="5" width="16.4" height="10" rx="1.8" />
      <path d="M5 8h.01M8.3 8h.01M11.6 8h.01M15 8h.01M6 12h8" />
    </>
  ),
  home: <path d="M3 3h6v6H3zM11 3h6v6h-6zM3 11h6v6H3zM11 11h6v6h-6z" />,
  gear: (
    <>
      <path d="M3 6h7M14 6h3M3 14h3M10 14h7" />
      <circle cx="12" cy="6" r="2" />
      <circle cx="8" cy="14" r="2" />
    </>
  ),
  check: <path d="M4 10.5l4 4 8-9" />,
  moon: <path d="M16 11.5A6.5 6.5 0 0 1 8.5 4a6.5 6.5 0 1 0 7.5 7.5z" />,
  alert: <path d="M10 3l7.5 13.5h-15zM10 8.5v3.5M10 14.4h.01" />,
  clock: (
    <>
      <circle cx="10" cy="10" r="7" />
      <path d="M10 6v4l2.5 2" />
    </>
  ),
  up: <path d="M4 12.5l6-6 6 6" />,
  down: <path d="M4 7.5l6 6 6-6" />,
  off: <path d="M5 5l10 10M15 5L5 15" />,
} satisfies Record<string, ReactNode>;

export type IconName = keyof typeof PATHS;

export function Icon({ name, size = 18 }: { name: IconName; size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {PATHS[name]}
    </svg>
  );
}

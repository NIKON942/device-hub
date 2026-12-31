import { useText } from "../i18n";

export const SIDE = { min: 160, usual: 180, max: 280 };
const STEP = 10;

const fit = (width: number) => Math.round(Math.min(SIDE.max, Math.max(SIDE.min, width)));

interface Props {
  width: number;
  /** Під час руху: лише показати. */
  show(width: number): void;
  save(width: number): void;
}

/** Правий край бічної панелі: тягнути мишею або рухати стрілками, подвійний клік повертає звичайну ширину. */
export function SideEdge({ width, show, save }: Props) {
  const { t } = useText();
  const keys: Record<string, number> = { ArrowLeft: width - STEP, ArrowRight: width + STEP, Home: SIDE.min, End: SIDE.max };
  return (
    <div
      className="edge"
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      aria-label={t("nav.width")}
      aria-valuenow={width}
      aria-valuemin={SIDE.min}
      aria-valuemax={SIDE.max}
      title={t("nav.width.hint")}
      style={{ left: width - 4 }}
      onPointerDown={(e) => e.button === 0 && e.currentTarget.setPointerCapture(e.pointerId)}
      onPointerMove={(e) => e.currentTarget.hasPointerCapture(e.pointerId) && show(fit(e.clientX))}
      onLostPointerCapture={() => save(width)}
      onDoubleClick={() => save(SIDE.usual)}
      onKeyDown={(e) => {
        const next = keys[e.key];
        if (next === undefined || e.ctrlKey || e.altKey) return;
        e.preventDefault();
        save(fit(next));
      }}
    />
  );
}

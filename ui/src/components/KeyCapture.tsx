import type { Combo } from "../api";
import { combo } from "../hid";
import { useText } from "../i18n";

/** Чекає на комбінацію клавіш. Esc або клік деінде скасовує. */
export function KeyCapture({ label, done, cancel }: { label: string; done(keys: Combo): void; cancel(): void }) {
  const { t } = useText();
  return (
    <button
      className="key"
      aria-pressed="true"
      aria-label={`${label}. ${t("keys.press")}`}
      autoFocus
      onBlur={cancel}
      onKeyDown={(e) => {
        e.preventDefault();
        if (e.code === "Escape") return cancel();
        const keys = combo(e.nativeEvent);
        if (keys) done(keys);
      }}
    >
      {t("keys.press")}
    </button>
  );
}

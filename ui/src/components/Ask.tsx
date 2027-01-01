import { useLayoutEffect, useRef } from "react";
import { type Change, type Connection, type WriteKind, writeKind } from "../api";
import { type Key, useText } from "../i18n";
import { Icon } from "./Icon";

const first = (kind: WriteKind): Key => {
  if (kind === "keyboardBase" || kind === "keyboardFn") return "consent.first.keys";
  if (kind === "keyboardMacros") return "consent.first.macros";
  if (kind === "keyboardOptions") return "consent.first.options";
  if (kind === "keyboardClock") return "consent.first.clock";
  if (kind === "keyboardSide") return "consent.first.side";
  if (kind === "keyboardLive") return "consent.first.live";
  if (kind === "keyboardScreen") return "consent.first.screen";
  if (kind === "chromaBrightness" || kind === "chromaGame") return "consent.first.chroma";
  if (kind.startsWith("chroma")) return "consent.first.chromaLight";
  if (kind.startsWith("keyboard")) return "consent.first.keyboard";
  return kind.startsWith("mouse") ? "consent.first.mouse" : "consent.first.buds";
};

/** Питання перед першим записом нового типу, перед гучним звуком і перед поверненням кнопок. */
type Props = { change: Change; connection: Connection | null; /** Скільки всього після скидання не повернути навіть із файлу. */ lost: number; yes(): void; no(): void };

export function Ask({ change, connection, lost, yes, no }: Props) {
  const { t } = useText();
  const cancel = useRef<HTMLButtonElement>(null);
  // Фокус на безпечній відповіді: зайвий Enter нічого не запише.
  useLayoutEffect(() => cancel.current?.focus(), [change]);
  const kind = writeKind(change);
  if (!kind) return null;
  const over = kind.startsWith("keyboard") && connection === "dongle" ? ` ${t("consent.dongle")}` : "";
  const [text, button]: [string, Key] =
    change.type === "find"
      ? [t("consent.find"), "consent.find.yes"]
      : change.type === "resetKeyboard"
        ? [t("consent.reset") + (lost ? ` ${t("backup.lost", { n: lost })}` : ""), "consent.reset.yes"]
        : change.type === "restoreButtons"
        ? [t("consent.restore"), "consent.restore.yes"]
        : [t(first(kind), { what: t(`kind.${kind}`) }) + over, "consent.write"];
  return (
    <div className="ask" role="alertdialog" aria-label={text} onKeyDown={(e) => e.key === "Escape" && no()}>
      <Icon name="alert" size={16} />
      <p>{text}</p>
      <button ref={cancel} className="key" onClick={no}>
        {t("action.cancel")}
      </button>
      <button className="key main" onClick={yes}>
        {t(button)}
      </button>
    </div>
  );
}

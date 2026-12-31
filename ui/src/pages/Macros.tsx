import { useState } from "react";
import type { KeyBind, KeyboardDetails, Macro } from "../api";
import { MacroEditor } from "../components/MacroEditor";
import { Note, Row, Select } from "../components/controls";
import { useText } from "../i18n";
import { bytes, EMPTY, freeSlot, isSound, MAX_REPEAT, MEMORY, trim } from "../macros";
import { byKey, Foot, keyTitle, same, type Tab } from "./Keyboard";

/** Макрос, який запускає ця дія, також і записаний іншою програмою в іншому режимі. */
const macroOf = ({ action: a }: KeyBind) => (a.type === "macro" ? a.index : a.type === "other" && a.raw[0] === 6 ? a.raw[1] : null);

/** Клавіші, на яких стоїть макрос. */
function usedBy(d: KeyboardDetails, index: number): string[] {
  const on = (list: KeyBind[] | null, fn: boolean) => byKey(list ?? []).filter((b) => macroOf(b) === index).map((b) => keyTitle(b.key, fn));
  return [...on(d.base, false), ...on(d.fnLayer, true)];
}

const goodRepeat = (n: number) => Number.isInteger(n) && n >= 1 && n <= MAX_REPEAT;

export function Macros({ device, snapshot, d, draft, edit }: Tab & { draft: Macro[] | null; edit(m: Macro[] | null): void }) {
  const { t, number } = useText();
  const saved = d.macros;
  const now = draft ?? saved ?? [];
  const [chosen, setChosen] = useState(0);
  const at = now[chosen] ? chosen : now.findIndex((m) => m.steps.length > 0 || m === draft?.at(-1));
  const macro = now[at];
  const put = (m: Macro) => edit(now.map((x, i) => (i === at ? m : x)));
  const free = freeSlot(now);
  const add = () => {
    if (free === null) return;
    // Назва одразу відрізняє нове місце від порожнього.
    const fresh = { ...EMPTY, name: t("macro.default", { n: free + 1 }) };
    edit(free < now.length ? now.map((m, i) => (i === free ? fresh : m)) : [...now, fresh]);
    setChosen(free);
  };
  const keys = macro ? usedBy(d, at) : [];
  const used = bytes(now);
  // Макрос іншої програми може лишитися на місці, яким був.
  const good = now.every((m, i) => goodRepeat(m.repeat) && (isSound(m.steps) || same({ ...m, name: "" }, { ...saved?.[i], name: "" }))) && used <= MEMORY;
  const names = now.flatMap((m, i) => (m.steps.length || m.name ? [{ value: String(i), label: m.name || t("macro.default", { n: i + 1 }) }] : []));
  const next = trim(now);
  return (
    <>
      {saved === null && <Note>{t("macro.unknown")}</Note>}
      {d.unsure.includes("keyboardMacros") && <Note>{t("macro.interrupted")}</Note>}
      <div>
        <Row label={t("macro.one")} first write="keyboardMacros">
          <span className="seg">
            {names.length > 0 && <Select label={t("macro.one")} value={String(at)} options={names} onChange={(v) => setChosen(Number(v))} />}
            <button className="key" disabled={free === null || saved === null} onClick={add}>
              {t("macro.new")}
            </button>
            {macro && (
              <button className="key" disabled={keys.length > 0} onClick={() => put(EMPTY)}>
                {t("macro.remove")}
              </button>
            )}
          </span>
        </Row>
        {macro ? <MacroEditor key={at} macro={macro} edit={put} /> : <p className="hint">{t("macro.none")}</p>}
        {macro && (
          <Row label={t("macro.keys")}>
            <span className="value">{keys.length ? keys.join(", ") : t(saved?.[at]?.steps.length ? "macro.assign" : "macro.applyFirst")}</span>
          </Row>
        )}
        <Row label={t("macro.memory")}>
          <span className={used > MEMORY ? "level low" : "level"}>
            <span className="bar wide" aria-hidden="true">
              <i style={{ width: `${Math.min(100, (used / MEMORY) * 100)}%` }} />
            </span>
            {t("macro.bytes", { used: number(used), all: number(MEMORY) })}
          </span>
        </Row>
      </div>
      <Foot
        device={device}
        snapshot={snapshot}
        write="keyboardMacros"
        known={saved !== null}
        saved={saved !== null}
        dirty={!same(next, saved ?? [])}
        good={good}
        cancel={draft ? () => edit(null) : undefined}
        change={() => ({ type: "macros", macros: next })}
      />
    </>
  );
}

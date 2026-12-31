import { useEffect, useRef, useState } from "react";
import type { Macro, MacroStep } from "../api";
import { KEY_USAGES, usageName, usageOf } from "../hid";
import { type Key, useText } from "../i18n";
import { fromPresses, isSound, MAX_PAUSE, MAX_REPEAT, MIN_PAUSE, move, type Press, remove, replaceKey } from "../macros";
import { Icon } from "./Icon";
import { Note, Row, Select, Switch } from "./controls";

/** Без натискань стільки мілісекунд запис зупиняється сам: так його можна закінчити й без миші. */
const IDLE = 4000;
const MOUSE: Record<number, Key> = { 1: "button.left", 2: "button.right", 4: "button.middle" };
export const LONGEST_NAME = 40;

/** Записує натискання, доки не зупинять. Усі клавіші забирає собі, тож Tab і Esc теж потрапляють у макрос. */
function Recorder({ done }: { done(all: Press[]): void }) {
  const { t } = useText();
  const [all, setAll] = useState<Press[]>([]);
  const finish = useRef(done);
  useEffect(() => {
    finish.current = done;
  });
  useEffect(() => {
    const listen = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const key = usageOf(e.code);
      if (e.repeat || key === undefined) return;
      setAll((list) => [...list, { key, down: e.type === "keydown", at: e.timeStamp }]);
    };
    window.addEventListener("keydown", listen, true);
    window.addEventListener("keyup", listen, true);
    return () => {
      window.removeEventListener("keydown", listen, true);
      window.removeEventListener("keyup", listen, true);
    };
  }, []);
  useEffect(() => {
    const timer = setTimeout(() => finish.current(all), IDLE);
    return () => clearTimeout(timer);
  }, [all]);
  const presses = all.filter((p) => p.down);
  return (
    <span className="seg items-center">
      <span className="muted" role="status">
        {presses.length ? presses.slice(-6).map((p) => usageName(p.key)).join(" ") : t("macro.recording")}
      </span>
      <button className="key" aria-pressed="true" onClick={() => done(all)}>
        {t("macro.stop")}
      </button>
    </span>
  );
}

/** Кроки одного макросу. `edit` лише змінює чернетку. */
export function MacroEditor({ macro, edit }: { macro: Macro; edit(m: Macro): void }) {
  const { t } = useText();
  const [recording, setRecording] = useState(false);
  const [real, setReal] = useState(true);
  const { steps } = macro;
  const set = (next: MacroStep[]) => edit({ ...macro, steps: next });
  // Чужий макрос із залишеною натиснутою клавішею чи незнайомим кроком не правимо: зламали б його.
  const foreign = !isSound(steps) && !steps.some((s) => s.type === "pause" && !(s.ms >= MIN_PAUSE && s.ms <= MAX_PAUSE));
  const record = (all: Press[]) => {
    setRecording(false);
    const next = fromPresses(all, real);
    if (next.length) set(next);
  };
  const what = (s: MacroStep): string => {
    switch (s.type) {
      case "down":
        return t("macro.down");
      case "up":
        return t("macro.up", { key: usageName(s.key) });
      case "press":
        return t("macro.press", { button: t(MOUSE[s.button] ?? "about.unknown") });
      case "release":
        return t("macro.release", { button: t(MOUSE[s.button] ?? "about.unknown") });
      case "pause":
        return t("macro.pause");
      case "other":
        return t("button.other", { code: s.raw.map((b) => b.toString(16).padStart(2, "0")).join(" ") });
    }
  };
  return (
    <>
      <Row label={t("macro.name")}>
        <input className="field wide" aria-label={t("macro.name")} value={macro.name} maxLength={LONGEST_NAME} onChange={(e) => edit({ ...macro, name: e.target.value })} />
      </Row>
      <Row label={t("macro.record")}>
        {recording ? (
          <Recorder done={record} />
        ) : (
          <button className="key" onClick={() => setRecording(true)}>
            {t(steps.length ? "macro.startOver" : "macro.start")}
          </button>
        )}
      </Row>
      <Row label={t("macro.realPauses")}>
        <Switch label={t("macro.realPauses")} on={real} disabled={recording} onChange={setReal} />
      </Row>
      <Row label={t("macro.repeat")}>
        <input
          className="field"
          type="number"
          min={1}
          max={MAX_REPEAT}
          disabled={foreign}
          aria-label={t("macro.repeat")}
          value={Number.isNaN(macro.repeat) ? "" : macro.repeat}
          onChange={(e) => edit({ ...macro, repeat: e.target.valueAsNumber })}
        />
      </Row>
      {foreign && <Note>{t("macro.foreign")}</Note>}
      {steps.length > 0 && (
        <ol className="steps" aria-label={t("macro.steps")}>
          {steps.map((s, i) => (
            <li key={i}>
              <span className="n">{i + 1}</span>
              <span>{what(s)}</span>
              {s.type === "down" && !foreign && (
                <Select
                  label={`${i + 1}. ${t("macro.down")}`}
                  value={String(s.key)}
                  options={KEY_USAGES.map((u) => ({ value: String(u), label: usageName(u) }))}
                  onChange={(v) => {
                    const next = replaceKey(steps, i, Number(v));
                    if (isSound(next)) set(next);
                  }}
                />
              )}
              {s.type === "down" && foreign && usageName(s.key)}
              {s.type === "pause" && (
                <>
                  <input
                    className="field"
                    type="number"
                    min={MIN_PAUSE}
                    max={MAX_PAUSE}
                    step={10}
                    disabled={foreign}
                    aria-label={`${i + 1}. ${t("macro.pauseMs")}`}
                    value={Number.isNaN(s.ms) ? "" : s.ms}
                    onChange={(e) => set(steps.map((x, j) => (j === i ? { type: "pause", ms: e.target.valueAsNumber } : x)))}
                  />
                  {t("macro.ms")}
                </>
              )}
              {!foreign && (
                <span className="right">
                  <button className="key square" aria-label={t("macro.moveUp", { n: i + 1 })} disabled={!move(steps, i, -1)} onClick={() => set(move(steps, i, -1)!)}>
                    <Icon name="up" size={14} />
                  </button>
                  <button className="key square" aria-label={t("macro.moveDown", { n: i + 1 })} disabled={!move(steps, i, 1)} onClick={() => set(move(steps, i, 1)!)}>
                    <Icon name="down" size={14} />
                  </button>
                  <button className="key square" aria-label={t("macro.removeStep", { n: i + 1 })} onClick={() => set(remove(steps, i))}>
                    <Icon name="off" size={14} />
                  </button>
                </span>
              )}
            </li>
          ))}
        </ol>
      )}
      {!foreign && (
        <Row label={t("macro.add")}>
          <span className="seg">
            <button className="key" onClick={() => set([...steps, { type: "down", key: 0x04 }, { type: "pause", ms: 30 }, { type: "up", key: 0x04 }])}>
              {t("macro.addKey")}
            </button>
            <button className="key" onClick={() => set([...steps, { type: "pause", ms: 100 }])}>
              {t("macro.pause")}
            </button>
            {[1, 2].map((button) => (
              <button key={button} className="key" onClick={() => set([...steps, { type: "press", button }, { type: "pause", ms: 30 }, { type: "release", button }])}>
                {t(MOUSE[button]!)}
              </button>
            ))}
          </span>
        </Row>
      )}
    </>
  );
}

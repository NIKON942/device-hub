import { useRef, useState } from "react";
import type { KeyboardOptions } from "../api";
import { type Backup, exported, fitting, imported, lost, pending } from "../backup";
import { useChanges } from "../changes";
import { Note, Row, Select, Switch } from "../components/controls";
import { type Key, useText } from "../i18n";
import { Foot, same, type Tab } from "./Keyboard";

const SLEEP: Key[] = ["options.sleep.0", "options.sleep.1", "options.sleep.2", "options.sleep.3"];
/** У порядку, в якому їх треба застосовувати: клавіша посилається на вже записаний макрос. */
const PARTS: [keyof Backup, ...Key[]][] = [
  ["macros", "tab.macros"],
  ["base", "tab.keys", "bind.base"],
  ["fnLayer", "tab.keys", "bind.fn"],
  ["options", "tab.options"],
  ["paint", "tab.paint"],
  ["lighting", "tab.light"],
];

/** Вибір із чисел. Значення, якого клавіатурі ще не записували, показуємо як невідоме. */
function Level(p: { label: string; value: number; options: [number, string][]; onChange(v: number): void }) {
  const { t } = useText();
  const known = p.options.some(([v]) => v === p.value);
  return (
    <Select
      label={p.label}
      value={String(p.value)}
      options={[...(known ? [] : [[p.value, t("about.unknown")] as [number, string]]), ...p.options].map(([v, label]) => ({ value: String(v), label }))}
      onChange={(v) => p.onChange(Number(v))}
    />
  );
}

export function Options({ device, snapshot, d, draft, edit, load }: Tab & { draft: KeyboardOptions | null; edit(o: KeyboardOptions | null): void; load(b: Backup): void }) {
  const { t } = useText();
  const { send } = useChanges();
  const input = useRef<HTMLInputElement>(null);
  const [result, setResult] = useState<string | null>(null);
  const saved = d.options;
  const now = draft ?? saved;
  const set = (patch: Partial<KeyboardOptions>) => now && edit({ ...now, ...patch });
  const gone = lost(d);
  const save = () => {
    const url = URL.createObjectURL(new Blob([exported(d)], { type: "application/json" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = "device-hub-keyboard.json";
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
    setResult(t("backup.saved") + (gone ? ` ${t("backup.lost", { n: gone })}` : ""));
  };
  const open = async (file: File) => {
    const parts = imported(await file.text());
    if (!parts) return setResult(t("backup.bad"));
    const { backup, skipped } = fitting(parts, d);
    load(backup);
    const left = pending(backup, d);
    // Макрос, що стоїть на клавіші, прибрати не можна: коли файл клавішам макросів не дає, вони перші.
    const played = [...(backup.base ?? []), ...(backup.fnLayer ?? [])].some((b) => b.action.type === "macro");
    const order = played ? PARTS : [...PARTS.slice(1, 3), PARTS[0]!, ...PARTS.slice(3)];
    const list = order.filter(([part]) => left.includes(part)).map(([, tab, layer]) => (layer ? `${t(tab!)} (${t(layer)})` : t(tab!)));
    setResult((list.length ? t("backup.loaded", { list: list.join(", ") }) : t("backup.same")) + (skipped ? ` ${t("backup.skipped", { n: skipped })}` : ""));
  };
  return (
    <>
      {now ? (
        <div>
          <Row label={t("options.altF4")} first write="keyboardOptions">
            <Switch label={t("options.altF4")} on={now.lockAltF4} onChange={(lockAltF4) => set({ lockAltF4 })} />
          </Row>
          <Row label={t("options.windows")}>
            {now.lockWindows === null ? (
              // Перемикач показав би "вимкнено", хоча щось одне таки заблоковано.
              <Select
                label={t("options.windows")}
                value=""
                options={[
                  { value: "", label: t("options.one") },
                  { value: "on", label: t("options.both") },
                  { value: "off", label: t("options.none") },
                ]}
                onChange={(v) => v && set({ lockWindows: v === "on" })}
              />
            ) : (
              <Switch label={t("options.windows")} on={now.lockWindows} onChange={(lockWindows) => set({ lockWindows })} />
            )}
          </Row>
          <Row label={t("options.sleep")}>
            <Level label={t("options.sleep")} value={now.sleep} options={SLEEP.map((name, i) => [i, t(name)])} onChange={(sleep) => set({ sleep })} />
          </Row>
          <Row label={t("options.response")}>
            <Level
              label={t("options.response")}
              value={now.response}
              options={[1, 2, 3, 4, 5].map((n) => [n, n === 1 ? t("options.fastest") : n === 5 ? t("options.safest") : String(n)])}
              onChange={(response) => set({ response })}
            />
          </Row>
        </div>
      ) : (
        <Note>{t("options.unknown")}</Note>
      )}
      <div>
        <Row label={t("backup.title")} first>
          <span className="seg">
            <button className="key" disabled={!d.recalled} onClick={save}>
              {t("backup.export")}
            </button>
            <button className="key" disabled={!d.recalled} onClick={() => input.current?.click()}>
              {t("backup.import")}
            </button>
          </span>
        </Row>
        <input
          ref={input}
          type="file"
          accept=".json,application/json"
          hidden
          aria-label={t("backup.import")}
          onChange={(e) => {
            const file = e.target.files?.[0];
            // Той самий файл можна вибрати ще раз.
            e.target.value = "";
            if (file) void open(file);
          }}
        />
        {result && (
          <p className="hint" role="status">
            {result}
          </p>
        )}
        <Row label={t("reset.title")} write="keyboardReset">
          <button className="key" disabled={device.connection !== "cable" || !d.recalled} onClick={() => send({ type: "resetKeyboard" })}>
            {t("reset.do")}
          </button>
        </Row>
      </div>
      <Foot
        device={device}
        snapshot={snapshot}
        write="keyboardOptions"
        known={saved !== null}
        saved={saved !== null}
        dirty={!same(now, saved)}
        good={!!now && now.lockWindows !== null && now.sleep <= 3 && now.response >= 1 && now.response <= 5}
        cancel={draft ? () => edit(null) : undefined}
        change={() => ({ type: "keyboardOptions", ...now! })}
      />
    </>
  );
}

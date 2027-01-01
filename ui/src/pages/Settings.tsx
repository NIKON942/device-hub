import { nameOf } from "../models";
import { useEffect, useState } from "react";
import { type Api, type DeviceId, type Scenario, type Snapshot, type Update, type UpdateStage, kindOf } from "../api";
import { Row, Segments, Select, Switch, Tabs, Value } from "../components/controls";
import { type Key, useText } from "../i18n";
import type { Draft } from "../theme";
import { PopupSettings } from "./PopupSettings";
import { ThemeSettings } from "./ThemeSettings";

const SCENARIOS: Scenario[] = ["ready", "low", "asleep", "absent", "busy", "refusing", "bluetooth"];
const THRESHOLDS = ["30,15", "20,10", "15,5", "20", "10"];

const SHORTCUTS: [what: Key, keys: Key][] = [
  ["shortcuts.next", "shortcuts.next.keys"],
  ["shortcuts.group", "shortcuts.group.keys"],
  ["shortcuts.page", "shortcuts.page.keys"],
  ["shortcuts.tab", "shortcuts.tab.keys"],
  ["shortcuts.row", "shortcuts.row.keys"],
];

export interface Props {
  snapshot: Snapshot;
  api: Api;
  /** Виконує команду й показує помилку, якщо вона не вдалася. */
  run(command: Promise<void>): void;
  /** Тимчасово показує вікно в інших кольорах, `undefined` повертає збережені. */
  preview(draft: Draft | undefined): void;
}

const TABS = { main: "settings.tab.main", themes: "settings.tab.themes", popup: "settings.tab.popup" } as const satisfies Record<string, Key>;
type Tab = keyof typeof TABS;

export function SettingsPage(props: Props) {
  const { t } = useText();
  const [tab, setTab] = useState<Tab>("main");
  return (
    <>
      <div className="head">
        <h1>{t("settings.title")}</h1>
      </div>
      <Tabs value={tab} options={(Object.keys(TABS) as Tab[]).map((value) => ({ value, label: t(TABS[value]) }))} onChange={(v) => setTab(v)} />
      {tab === "main" && <Main {...props} />}
      {tab === "themes" && <ThemeSettings {...props} />}
      {tab === "popup" && <PopupSettings {...props} />}
    </>
  );
}

/** Сама програма нічого не перевіряє й не встановлює: лише відповідь на кнопку. */
function Updates({ version, portable, api, run }: { version: string; portable: boolean } & Pick<Props, "api" | "run">) {
  const { t } = useText();
  const [found, setFound] = useState<Update | "busy">();
  const [stage, setStage] = useState<UpdateStage>();
  useEffect(() => api.onUpdate(setStage), [api]);
  const check = async () => {
    setFound("busy");
    try {
      setFound(await api.checkUpdate());
    } catch (error) {
      setFound(undefined);
      throw error;
    }
  };
  const install = async (next: string) => {
    setStage({ stage: "loading", percent: 0 });
    try {
      await api.installUpdate(next);
    } catch (error) {
      setStage(undefined);
      throw error;
    }
  };
  const text = () => {
    if (stage) return stage.stage === "loading" ? t("update.loading", { percent: stage.percent }) : t(`update.${stage.stage}`);
    if (!found) return t(portable ? "update.portable" : "update.now", { version });
    if (found === "busy") return t("update.busy");
    return found.state === "newer" ? t("update.newer", { version: found.version, now: version }) : t(`update.${found.state}`, { version });
  };
  const newer = typeof found === "object" && found.state === "newer" ? found : null;
  return (
    <>
      <Row label={t("update.title")}>
        <div className="seg" style={{ alignItems: "center", gap: 12 }}>
          <span className="muted" role="status">
            {text()}
          </span>
          {!newer && (
            <button className="key" disabled={found === "busy" || stage !== undefined} onClick={() => run(check())}>
              {t("update.check")}
            </button>
          )}
          {newer && (
            <button className="key" onClick={() => run(api.openRelease())}>
              {t("update.open")}
            </button>
          )}
          {newer?.install && (
            <button className="key main" disabled={stage !== undefined} onClick={() => run(install(newer.version))}>
              {t("update.install")}
            </button>
          )}
        </div>
      </Row>
      {newer?.install && <p className="hint">{t("update.hint")}</p>}
    </>
  );
}

function Main({ snapshot, api, run }: Props) {
  const { t } = useText();
  const s = snapshot.settings;
  const set = (patch: Parameters<Api["changeSettings"]>[0]) => run(api.changeSettings(patch));
  const thresholds = s.lowThresholds.join(",");
  const choices = THRESHOLDS.includes(thresholds) ? THRESHOLDS : [thresholds, ...THRESHOLDS];
  return (
    <>
      <div>
        <Row label={t("settings.language")} first>
          <Segments
            label={t("settings.language")}
            value={s.language}
            options={[
              { value: "uk", label: "Українська" },
              { value: "en", label: "English" },
            ]}
            onChange={(language) => set({ language })}
          />
        </Row>
        <Row label={t("settings.autostart")}>
          <Switch label={t("settings.autostart")} on={snapshot.autostart} onChange={(on) => run(api.setAutostart(on))} />
        </Row>
        <Row label={t("settings.block")}>
          <Switch label={t("settings.block")} on={s.block} onChange={(block) => set({ block })} />
        </Row>
        {s.block && (
          <Row label={t("settings.blockPlace")}>
            {s.blockOffset === null ? (
              <span className="muted">{t("settings.blockPlace.autoOn")}</span>
            ) : (
              <button className="key" onClick={() => set({ blockOffset: null })}>
                {t("settings.blockPlace.auto")}
              </button>
            )}
          </Row>
        )}
        <Row label={t("settings.low")}>
          <Switch label={t("settings.low")} on={s.lowBattery} onChange={(lowBattery) => set({ lowBattery })} />
        </Row>
        <Row label={t("settings.lowThresholds")}>
          <Select
            label={t("settings.lowThresholds")}
            value={thresholds}
            options={choices.map((value) => ({
              value,
              label: value
                .split(",")
                .map((percent) => t("battery.percent", { percent }))
                .join(", "),
            }))}
            onChange={(v) => set({ lowThresholds: v.split(",").map(Number) })}
          />
        </Row>
        <Updates version={snapshot.version} portable={snapshot.portable} api={api} run={run} />
      </div>
      <section>
        <div className="head" style={{ marginTop: 20 }}>
          <h1>{t("shortcuts.title")}</h1>
        </div>
        {SHORTCUTS.map(([what, keys], i) => (
          <Value key={what} label={t(what)} first={i === 0}>
            {t(keys)}
          </Value>
        ))}
      </section>
      {snapshot.sim && (
        <section>
          <div className="head" style={{ marginTop: 20 }}>
            <h1>{t("settings.sim")}</h1>
            <span className="state">{t("app.sim")}</span>
          </div>
          {(Object.entries(snapshot.sim) as [DeviceId, Scenario][]).map(([id, scenario], i) => (
            <Row key={id} label={nameOf(t, id, Object.keys(snapshot.sim!) as DeviceId[])} first={i === 0}>
              <Select
                label={nameOf(t, id, Object.keys(snapshot.sim!) as DeviceId[])}
                value={scenario}
                options={SCENARIOS.filter((s) => s !== "bluetooth" || kindOf(id) !== "buds").map((value) => ({ value, label: t(`sim.${value}`) }))}
                onChange={(next) => run(api.setScenario(id, next))}
              />
            </Row>
          ))}
        </section>
      )}
      <div className="foot">
        <span>
          {t("settings.where")}. {t("settings.background")}
        </span>
      </div>
    </>
  );
}

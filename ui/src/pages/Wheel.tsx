import type { PressAction, Snapshot, TurnAction } from "../api";
import { Note, Row, Select, Switch, Value } from "../components/controls";
import { type Key, useText } from "../i18n";
import type { Setter } from "./Buds";

const TURNS: TurnAction[] = ["volume", "tracks", "desktops", "arrows", "scroll", "scrollVertical", "nothing"];
const PRESSES: PressAction[] = ["screenshot", "mute", "playPause", "nothing"];
const ROWS = [
  ["turn", "wheel.turn", TURNS],
  ["press", "wheel.press", PRESSES],
  ["altTurn", "wheel.altTurn", TURNS],
  ["ctrlTurn", "wheel.ctrlTurn", TURNS],
  ["shiftTurn", "wheel.shiftTurn", TURNS],
  ["ctrlAltTurn", "wheel.ctrlAltTurn", TURNS],
] as const satisfies readonly (readonly [keyof Snapshot["settings"]["wheel"], Key, readonly (TurnAction | PressAction)[]])[];

/** Дії виконує програма, у клавіатуру тут нічого не пишеться, тож усе застосовується одразу. */
export function WheelTab({ snapshot, set }: { snapshot: Snapshot; set: Setter }) {
  const { t } = useText();
  const { wheel } = snapshot.settings;
  const change = (patch: Partial<typeof wheel>) => set({ wheel: { ...wheel, ...patch } });
  return (
    <>
      {snapshot.autohotkey && <Note>{t("wheel.autohotkey")}</Note>}
      <div>
        <Row label={t("wheel.on")} first>
          <Switch label={t("wheel.on")} on={wheel.on} onChange={(on) => change({ on })} />
        </Row>
        {wheel.on && <Value label={t("wheel.now")}>{t(`wheel.state.${snapshot.wheelState}`)}</Value>}
        <fieldset disabled={!wheel.on}>
          {ROWS.map(([field, label, options]) => (
            <Row key={field} label={t(label)}>
              <Select<TurnAction | PressAction>
                label={t(label)}
                value={wheel[field]}
                options={options.map((value) => ({ value, label: t(`wheel.do.${value}`) }))}
                onChange={(v) => change({ [field]: v })}
              />
            </Row>
          ))}
          <Row label={t("wheel.pause")}>
            <Switch label={t("wheel.pause")} on={wheel.pauseFullscreen} onChange={(pauseFullscreen) => change({ pauseFullscreen })} />
          </Row>
        </fieldset>
      </div>
      <p className="hint">{t("wheel.hint")}</p>
      <div className="foot">
        <span>{t("wheel.where")}</span>
      </div>
    </>
  );
}

import type { Live as Settings } from "../api";
import { useChanges } from "../changes";
import { Colors, Note, Range, Row, Segments, Select, Switch, Unverified, Value } from "../components/controls";
import { useText } from "../i18n";
import type { Setter } from "./Buds";
import type { Tab } from "./Keyboard";

const MODES = ["off", "music", "animation"] as const;
const SCHEMES = ["rainbow", "gradient", "cycle", "traffic", "color", "pulse"] as const;
const ANIMATIONS = ["wave", "breathe", "ripple", "rain", "stars"] as const;

/** Кадри малює програма, у пам'ять клавіатури нічого не йде, тож усе застосовується одразу. */
export function Live({ device, snapshot, set }: Tab & { set: Setter }) {
  const { t } = useText();
  const { send, consents } = useChanges();
  const { live } = snapshot.settings;
  const change = (patch: Partial<Settings>) => set({ live: { ...live, ...patch } });
  const checked = consents.includes("keyboardLive");
  const cable = device.connection === "cable";
  const music = live.mode === "music";
  const colored = live.mode === "animation" ? live.animation !== "wave" : music && live.scheme === "color";
  return (
    <>
      {!cable && <Note>{t("live.cable")}</Note>}
      <div>
        {!checked && (
          <Row label={t("live.check")} first>
            <Unverified write="keyboardLive" />
            <button className="key main" disabled={!cable || device.link !== "ready"} onClick={() => send({ type: "liveTry" })}>
              {t("live.try")}
            </button>
          </Row>
        )}
        <fieldset disabled={!checked}>
          <Row label={t("live.mode")} first={checked}>
            <Segments label={t("live.mode")} value={live.mode} options={MODES.map((value) => ({ value, label: t(`live.mode.${value}`) }))} onChange={(mode) => change({ mode })} />
          </Row>
          {checked && <Value label={t("wheel.now")}>{t(`live.state.${snapshot.liveState}`)}</Value>}
          {live.mode === "animation" ? (
            <Row label={t("live.animation")}>
              <Select label={t("live.animation")} value={live.animation} options={ANIMATIONS.map((value) => ({ value, label: t(`live.animation.${value}`) }))} onChange={(animation) => change({ animation })} />
            </Row>
          ) : (
            <Row label={t("live.scheme")}>
              <Select label={t("live.scheme")} disabled={!music} value={live.scheme} options={SCHEMES.map((value) => ({ value, label: t(`live.scheme.${value}`) }))} onChange={(scheme) => change({ scheme })} />
            </Row>
          )}
          <Row label={t("light.color")}>
            <Colors label={t("light.color")} value={live.color} disabled={!colored} onChange={(color) => change({ color })} />
          </Row>
          <Row label={t("light.brightness")}>
            <Range label={t("light.brightness")} min={1} max={5} value={live.brightness} disabled={live.mode === "off"} onChange={(brightness) => change({ brightness })} />
          </Row>
          {music ? (
            <Row label={t("live.sensitivity")}>
              <Range label={t("live.sensitivity")} min={1} max={5} value={live.sensitivity} onChange={(sensitivity) => change({ sensitivity })} />
            </Row>
          ) : (
            <Row label={t("light.speed")}>
              <Range label={t("light.speed")} min={1} max={5} value={live.speed} disabled={live.mode === "off"} onChange={(speed) => change({ speed })} />
            </Row>
          )}
          <Row label={t("live.darkLocked")}>
            <Switch label={t("live.darkLocked")} on={live.darkLocked} onChange={(darkLocked) => change({ darkLocked })} />
          </Row>
          <Row label={t("live.darkDisplay")}>
            <Switch label={t("live.darkDisplay")} on={live.darkDisplay} onChange={(darkDisplay) => change({ darkDisplay })} />
          </Row>
        </fieldset>
      </div>
      <p className="hint">{t("live.hint")}</p>
      <div className="foot">
        <span>{t("live.where")}</span>
      </div>
    </>
  );
}

import { useState } from "react";
import type { Api, BudsDetails, Combo, Device, Equalizer, Gesture, Noise, Snapshot, Tap, TapAction } from "../api";
import { useChanges } from "../changes";
import { KeyCapture } from "../components/KeyCapture";
import { Note, Row, Segments, Select, Switch, Unverified } from "../components/controls";
import { BudsPicture, type Callout, Drawing } from "../components/pictures";
import { comboName, fitsHotkey, hex } from "../hid";
import { useText } from "../i18n";

const NOISE: Noise[] = ["cancelling", "off", "transparency", "transparencyVoice"];
/** Прозорість із голосом програма не вмикає: чи підтримують її ці навушники, не підтверджено. */
const offered = (now: Noise[]) => NOISE.filter((m) => m !== "transparencyVoice" || now.includes(m));
const EQUALIZERS: Equalizer[] = ["natureBalance", "bassBoost", "clearVocals"];
const TOPS: Record<Tap, number> = { single: 6, double: 58, triple: 110, longHold: 162 };

function GestureChoice({ gesture: g }: { gesture: Gesture }) {
  const { t } = useText();
  const { send } = useChanges();
  // Дію, якої немає серед дозволених моделлю, показуємо, але вибрати її вдруге не можна.
  const all: TapAction[] = g.options.includes(g.action) ? g.options : [g.action, ...g.options];
  return (
    <Select
      label={t(`gesture.${g.side}.${g.tap}`)}
      value={g.action}
      options={all.map((value) => ({ value, label: t(`tap.${value}`, { code: g.rows.map((r) => hex(r[1])).join(" ") }) }))}
      onChange={(action) => send({ type: "gesture", side: g.side, tap: g.tap, action })}
    />
  );
}

export function NoiseRow({ buds, first }: { buds: BudsDetails; first?: boolean }) {
  const { t } = useText();
  const { send } = useChanges();
  return (
    <Row label={t("noise.title")} first={first} write="budsNoise">
      {buds.noise === null ? (
        <span className="value">{t("about.unknown")}</span>
      ) : (
        <Segments
          label={t("noise.title")}
          value={buds.noise}
          options={offered([buds.noise]).map((value) => ({ value, label: t(`noise.${value}`) }))}
          onChange={(mode) => send({ type: "noise", mode })}
        />
      )}
    </Row>
  );
}

function HoldRow({ cycle }: { cycle: Noise[] }) {
  const { t } = useText();
  const { send } = useChanges();
  const toggle = (mode: Noise) =>
    send({ type: "holdCycle", modes: NOISE.filter((m) => (m === mode ? !cycle.includes(m) : cycle.includes(m))) });
  return (
    <Row label={t("buds.hold")} write="budsHold">
      <div className="seg" role="group" aria-label={t("buds.hold")}>
        {offered(cycle).map((mode) => {
          const on = cycle.includes(mode);
          return (
            // Перемикати між одним режимом нічого.
            <button key={mode} className="key" aria-pressed={on} disabled={on && cycle.length <= 2} onClick={() => toggle(mode)}>
              {t(`noise.${mode}`)}
            </button>
          );
        })}
      </div>
    </Row>
  );
}

export function BudsSound({ buds }: { buds: BudsDetails }) {
  const { t } = useText();
  const { send } = useChanges();
  const callouts = buds.gestures.map((g): Callout => {
    const step = Object.keys(TOPS).indexOf(g.tap);
    return {
      side: g.side,
      top: TOPS[g.tap],
      point: [g.side === "left" ? 310 : 370, 50 + step * 6],
      label: t(`gesture.${g.side}.${g.tap}`),
      children: <GestureChoice gesture={g} />,
    };
  });
  return (
    <>
      <Drawing picture={<BudsPicture />} callouts={callouts} height={callouts.length ? 214 : undefined} />
      {callouts.length > 0 && <Unverified write="budsGesture" />}
      <div>
        <NoiseRow buds={buds} first />
        {buds.holdCycle && <HoldRow cycle={buds.holdCycle} />}
        {buds.holdCycle && <p className="hint">{t("buds.hold.hint")}</p>}
        {buds.equalizer && (
          <Row label={t("equalizer.title")} write="budsEqualizer">
            <Segments
              label={t("equalizer.title")}
              value={buds.equalizer}
              options={EQUALIZERS.map((value) => ({ value, label: t(`equalizer.${value}`) }))}
              onChange={(preset) => send({ type: "equalizer", preset })}
            />
          </Row>
        )}
        {buds.wearDetection !== null && (
          <Row label={t("buds.wear")} write="budsWear">
            <Switch label={t("buds.wear")} on={buds.wearDetection} onChange={(on) => send({ type: "wearDetection", on })} />
          </Row>
        )}
        {buds.gameMode !== null && (
          <Row label={t("buds.game")} write="budsGame">
            <Switch label={t("buds.game")} on={buds.gameMode} onChange={(on) => send({ type: "gameMode", on })} />
          </Row>
        )}
      </div>
    </>
  );
}

export function ConnectRow({ device, snapshot, first }: { device: Device; snapshot: Snapshot; first?: boolean }) {
  const { t } = useText();
  const { send } = useChanges();
  const on = device.link !== "absent";
  return (
    <Row label={t("buds.connection")} first={first}>
      <button
        className="key"
        disabled={snapshot.writes[device.device]?.state === "pending"}
        onClick={() => send({ type: on ? "disconnect" : "connect" })}
      >
        {t(on ? "buds.disconnect" : "buds.connect")}
      </button>
    </Row>
  );
}

function HotkeyRow({ name, snapshot, set }: { name: "connect" | "noise"; snapshot: Snapshot; set: Setter }) {
  const { t } = useText();
  const [capturing, setCapturing] = useState(false);
  const [bad, setBad] = useState(false);
  const { hotkeys } = snapshot.settings;
  const now = hotkeys[name];
  const save = (keys: Combo | null) => set({ hotkeys: { ...hotkeys, [name]: keys } });
  const label = t(`hotkey.${name}`);
  return (
    <>
      <Row label={label}>
        <span className="seg">
          {capturing ? (
            <KeyCapture
              label={label}
              cancel={() => setCapturing(false)}
              done={(keys) => {
                setCapturing(false);
                setBad(!fitsHotkey(keys));
                if (fitsHotkey(keys)) save(keys);
              }}
            />
          ) : (
            <button
              className="key"
              aria-label={label}
              onClick={() => {
                setBad(false);
                setCapturing(true);
              }}
            >
              {now ? comboName(now, (code) => t("keys.unknown", { code })) : t("hotkey.none")}
            </button>
          )}
          {now && !capturing && (
            <button className="key" onClick={() => save(null)}>
              {t("hotkey.clear")}
            </button>
          )}
        </span>
      </Row>
      {bad && <Note>{t("hotkey.bad")}</Note>}
      {now && snapshot.hotkeysTaken.includes(name) && <Note>{t("hotkey.taken")}</Note>}
    </>
  );
}

/** `false` - не збережено, причину програма вже показала. */
export type Setter = (patch: Parameters<Api["changeSettings"]>[0]) => Promise<boolean>;

export function BudsLink({ device, snapshot, set }: { device: Device; snapshot: Snapshot; set: Setter }) {
  const { t } = useText();
  const { send } = useChanges();
  const sound = device.details?.type === "buds" ? device.details.sound : null;
  return (
    <div>
      <ConnectRow device={device} snapshot={snapshot} first />
      {device.link === "ready" && (
        <Row label={t("buds.sound")}>
          {sound ? (
            <span className="value">{t("buds.soundOn")}</span>
          ) : (
            <button className="key" onClick={() => send({ type: "takeSound" })}>
              {t("buds.takeSound")}
            </button>
          )}
        </Row>
      )}
      <HotkeyRow name="connect" snapshot={snapshot} set={set} />
      <HotkeyRow name="noise" snapshot={snapshot} set={set} />
    </div>
  );
}

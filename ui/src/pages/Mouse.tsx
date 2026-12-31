import { useState } from "react";
import type { ButtonAction, ButtonState, Dpi, MouseDetails, Snapshot } from "../api";
import { useChanges } from "../changes";
import { type Draft, Helpers, newHelper, type Pick, useHelperName } from "../components/Helpers";
import { KeyCapture } from "../components/KeyCapture";
import { Note, Row, Segments, Select, Unverified } from "../components/controls";
import { type Callout, Drawing, mouseLayout, MousePicture, onMouse } from "../components/pictures";
import { comboName, hex } from "../hid";
import { isHelpers } from "../helpers";
import { type Key, useText } from "../i18n";
import type { Setter } from "./Buds";

/** HID consumer usage. */
export const MEDIA: [usage: number, key: Key][] = [
  [0xcd, "media.playPause"],
  [0xb5, "media.next"],
  [0xb6, "media.previous"],
  [0xe2, "media.mute"],
  [0xe9, "media.volumeUp"],
  [0xea, "media.volumeDown"],
];
const CHOICES: ButtonAction[] = [
  ...(["left", "right", "middle", "back", "forward"] as const).map((button) => ({ type: "click" as const, button })),
  { type: "dpiUp" },
  { type: "dpiDown" },
  { type: "dpiCycle" },
  ...MEDIA.map(([usage]) => ({ type: "media" as const, usage })),
  { type: "disabled" },
];
const KEYS = "keys";
const OWN = ["macro", "launch"] as const;
const HELPER = "helper:";

const same = (a: ButtonAction, b: ButtonAction) => JSON.stringify(sorted(a)) === JSON.stringify(sorted(b));
const sorted = (a: ButtonAction) => Object.entries(a).sort(([x], [y]) => x.localeCompare(y));

function useActionName() {
  const { t } = useText();
  return (action: ButtonAction, raw: number[]): string => {
    switch (action.type) {
      case "click":
        return t(`button.${action.button}`);
      case "key":
        return comboName(action, (code) => t("keys.unknown", { code }));
      case "media": {
        const known = MEDIA.find(([usage]) => usage === action.usage);
        return known ? t(known[1]) : t("button.media", { code: hex(action.usage) });
      }
      case "other":
        return t("button.other", { code: raw.map(hex).join(" ") });
      default:
        return t(`button.${action.type}`);
    }
  };
}

function ButtonChoice({ state, buttons, snapshot, busy, edit }: { state: ButtonState; buttons: ButtonState[]; snapshot: Snapshot; busy: boolean; edit(d: Draft): void }) {
  const { t } = useText();
  const { send } = useChanges();
  const name = useActionName();
  const helperName = useHelperName();
  const helpers = snapshot.settings.helpers.list;
  const helper = helpers.find((h) => isHelpers(state.action, h));
  const [capturing, setCapturing] = useState(false);
  const label = t(`mouse.button.${state.button}`);
  const set = (action: ButtonAction) => send({ type: "button", button: state.button, action });
  if (capturing) {
    return (
      <KeyCapture
        label={label}
        cancel={() => setCapturing(false)}
        done={(keys) => {
          setCapturing(false);
          set({ type: "key", ...keys });
        }}
      />
    );
  }
  const at = CHOICES.findIndex((c) => same(c, state.action));
  const own = at < 0 && !helper ? [{ value: "now", label: name(state.action, state.raw) }] : [];
  return (
    <Select
      label={label}
      value={helper ? HELPER + helper.key : at < 0 ? "now" : String(at)}
      options={[
        ...own,
        ...CHOICES.map((c, i) => ({ value: String(i), label: name(c, []) })),
        { value: KEYS, label: `${t("button.keys")}...` },
        ...helpers.map((h) => ({ value: HELPER + h.key, label: helperName(h) })),
        // Одна дія за раз, і лише доки є вільна клавіша.
        ...(busy || !newHelper(snapshot, buttons, "macro", "") ? [] : OWN).map((value) => ({ value, label: `${t(`helper.new.${value}`)}...` })),
      ]}
      onChange={(value) => {
        const action = CHOICES[Number(value)];
        const type = OWN.find((o) => o === value);
        if (type) {
          const fresh = newHelper(snapshot, buttons, type, t("macro.default", { n: helpers.length + 1 }));
          if (fresh) edit({ helper: fresh, button: state.button });
        } else if (value.startsWith(HELPER)) set({ type: "key", modifiers: 0, usage: Number(value.slice(HELPER.length)) });
        else if (value === KEYS) setCapturing(true);
        else if (action) set(action);
      }}
    />
  );
}

export const dpiName = ({ x, y }: Dpi) => (x === y ? String(x) : `${x} x ${y}`);

export function DpiRow({ mouse, first }: { mouse: MouseDetails; first?: boolean }) {
  const { t } = useText();
  const { send } = useChanges();
  const { stages, activeStage, dpi } = mouse;
  const active = activeStage === null ? undefined : stages[activeStage];
  // Діюче DPI може відрізнятися від збереженого рівня, наприклад після іншої програми.
  const now = dpi ?? active;
  return (
    <Row label={now ? t("mouse.stagesActive", { dpi: dpiName(now) }) : t("mouse.stages")} first={first} write="mouseStages">
      {stages.length === 0 ? (
        <span className="value">{t("about.unknown")}</span>
      ) : (
        <Segments
          label={t("mouse.stages")}
          value={active && now && dpiName(active) === dpiName(now) ? String(activeStage) : null}
          options={stages.map((s, i) => ({ value: String(i), label: dpiName(s) }))}
          onChange={(v) => send({ type: "stages", stages, active: Number(v) })}
        />
      )}
    </Row>
  );
}

export function PollingRow({ mouse }: { mouse: MouseDetails }) {
  const { t } = useText();
  const { send } = useChanges();
  return (
    <Row label={t("mouse.polling")} write="mousePolling">
      <Segments
        label={t("mouse.polling")}
        value={mouse.pollingHz === null ? null : String(mouse.pollingHz)}
        options={["125", "500", "1000"].map((value) => ({ value, label: t("mouse.hz", { hz: value }) }))}
        onChange={(hz) => send({ type: "polling", hz: Number(hz) })}
      />
    </Row>
  );
}

const MIN = 100;
const MAX = 14000;
const MAX_STAGES = 5;

function StagesEditor({ mouse, close }: { mouse: MouseDetails; close(): void }) {
  const { t } = useText();
  const { send } = useChanges();
  const [rows, setRows] = useState(() => mouse.stages.map((s, i) => ({ ...s, was: i })));
  const good = rows.every(({ x, y }) => [x, y].every((v) => Number.isInteger(v) && v >= MIN && v <= MAX));
  const field = (i: number, axis: "x" | "y") => (
    <input
      className="field"
      type="number"
      min={MIN}
      max={MAX}
      step={1}
      required
      aria-label={t(axis === "x" ? "mouse.stageX" : "mouse.stageY", { n: i + 1 })}
      value={Number.isNaN(rows[i]![axis]) ? "" : rows[i]![axis]}
      onChange={(e) => setRows(rows.map((r, j) => (j === i ? { ...r, [axis]: e.target.valueAsNumber } : r)))}
    />
  );
  const save = () => {
    // Активним лишається той самий рівень, а якщо його прибрано - перший.
    const active = Math.max(
      0,
      rows.findIndex((r) => r.was === mouse.activeStage),
    );
    send({ type: "stages", stages: rows.map(({ x, y }) => ({ x, y })), active });
    close();
  };
  return (
    <>
      {rows.map((_, i) => (
        <Row key={i} label={t("mouse.stageX", { n: i + 1 }).replace(/, X$/, "")}>
          <span className="levels items-center">
            X {field(i, "x")} Y {field(i, "y")}
            <button
              className="key"
              disabled={rows.length === 1}
              aria-label={t("mouse.removeStage", { n: i + 1 })}
              onClick={() => setRows(rows.filter((_, j) => j !== i))}
            >
              {t("mouse.remove")}
            </button>
          </span>
        </Row>
      ))}
      <Row label={<span className="muted">{t("mouse.stagesRange")}</span>}>
        <span className="seg">
          {rows.length < MAX_STAGES && (
            <button className="key" onClick={() => setRows([...rows, { x: 1600, y: 1600, was: -1 }])}>
              {t("mouse.addStage")}
            </button>
          )}
          <button className="key" onClick={close}>
            {t("action.cancel")}
          </button>
          <button className="key main" disabled={!good} onClick={save}>
            {t("consent.write")}
          </button>
        </span>
      </Row>
    </>
  );
}

const MINUTES = [1, 2, 3, 5, 10, 15];

function IdleRow({ mouse }: { mouse: MouseDetails }) {
  const { t } = useText();
  const { send } = useChanges();
  const now = mouse.idleSeconds;
  if (now === null) return null;
  const all = [...new Set([...MINUTES.map((m) => m * 60), now])].sort((a, b) => a - b);
  return (
    <Row label={t("mouse.idle")} write="mouseIdle">
      <Select
        label={t("mouse.idle")}
        value={String(now)}
        options={all.map((s) => ({ value: String(s), label: t("mouse.minutes", { n: Math.round(s / 6) / 10 }) }))}
        onChange={(seconds) => send({ type: "idle", seconds: Number(seconds) })}
      />
    </Row>
  );
}

export function MouseButtons({ mouse, id, snapshot, set, pick }: { mouse: MouseDetails; id: string | null; snapshot: Snapshot; set: Setter; pick: Pick }) {
  const { t } = useText();
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState<Draft | null>(null);
  const layout = mouseLayout(id);
  const callouts = mouse.buttons.map((state): Callout => {
    const { side, top, point } = layout.buttons[state.button];
    return { side, top, point: onMouse(layout, point), label: t(`mouse.button.${state.button}`), children: <ButtonChoice state={state} buttons={mouse.buttons} snapshot={snapshot} busy={!!draft} edit={setDraft} /> };
  });
  return (
    <>
      <Drawing picture={<MousePicture layout={layout} buttons={mouse.buttons.map((b) => b.button)} />} callouts={callouts} />
      {mouse.buttons.length === 0 ? <Note>{t("mouse.noButtons")}</Note> : <Unverified write="mouseButton" />}
      <Helpers key={draft?.helper.key} snapshot={snapshot} set={set} pick={pick} buttons={mouse.buttons} draft={draft} edit={setDraft} />
      <div>
        <DpiRow mouse={mouse} first />
        {editing ? (
          <StagesEditor mouse={mouse} close={() => setEditing(false)} />
        ) : (
          mouse.stages.length > 0 && (
            <Row label={t("mouse.stageValues")}>
              <button className="key" onClick={() => setEditing(true)}>
                {t("mouse.editStages")}
              </button>
            </Row>
          )
        )}
        <PollingRow mouse={mouse} />
        <IdleRow mouse={mouse} />
      </div>
    </>
  );
}

export function MousePower({ mouse }: { mouse: MouseDetails }) {
  const { t } = useText();
  const { send } = useChanges();
  const now = mouse.lowPercent;
  const all = [...new Set([5, 10, 15, 20, 25, ...(now === null ? [] : [now])])].sort((a, b) => a - b);
  return (
    <div>
      <Row label={t("mouse.threshold")} first write="mouseThreshold">
        <Segments
          label={t("mouse.threshold")}
          value={now === null ? null : String(now)}
          options={all.map((percent) => ({ value: String(percent), label: t("battery.percent", { percent }) }))}
          onChange={(percent) => send({ type: "lowThreshold", percent: Number(percent) })}
        />
      </Row>
    </div>
  );
}

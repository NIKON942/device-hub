import { type ReactNode, useEffect, useState } from "react";
import type { Change, Device, KeyAction, KeyBind, KeyboardDetails, KeyboardOptions, KeyClick, Layer, Lighting, Macro, Paint, Snapshot, WriteKind } from "../api";
import { useChanges } from "../changes";
import { Colors, Note, Range, Row, Segments, Select, Switch, Unverified } from "../components/controls";
import { KeyboardPicture } from "../components/KeyboardPicture";
import { KeyCapture } from "../components/KeyCapture";
import { DIRECTIONS, EFFECTS, FN, FN_TAKEN, KEYS, type Rgb } from "../effects";
import { comboName, hex } from "../hid";
import { errorKey, type Key, useText } from "../i18n";
import { Macros } from "./Macros";
import { MEDIA } from "./Mouse";
import type { Setter } from "./Buds";
import { Live } from "./Live";
import { Options } from "./Options";
import { type Chosen, Screen } from "./Screen";

export const KEYBOARD_TABS = ["light", "live", "paint", "keys", "macros", "screen", "options"] as const;
export type KeyboardTab = (typeof KEYBOARD_TABS)[number];

/** Типовий ефект клавіатури після скидання (AULA Toolkit, `resetKeyboard`). */
const LIGHT: Lighting = { mode: 11, color: [255, 255, 255], colorful: true, brightness: 5, speed: 3, direction: 0 };
/** Fn + пробіл, кома, крапка: медіа, якого на самій клавіатурі без F-ряду немає. */
const FN_START: KeyBind[] = [
  { key: 0x2c, action: { type: "media", usage: 0xcd } },
  { key: 0x36, action: { type: "media", usage: 0xb6 } },
  { key: 0x37, action: { type: "media", usage: 0xb5 } },
];
const CLICKS: KeyClick[] = ["left", "right", "middle", "double", "back", "forward", "scrollUp", "scrollDown"];
const ACTIONS: KeyAction[] = [
  ...MEDIA.map(([usage]) => ({ type: "media" as const, usage })),
  ...CLICKS.map((click) => ({ type: "mouse" as const, click })),
  { type: "disabled" },
];
const NAMES = new Map(KEYS.map((k) => [k.code, k.name]));

/** Rust віддає поля в іншому порядку, тож порівнюємо без нього. */
const plain = (value: unknown): string =>
  JSON.stringify(value, (_, v: unknown) =>
    v && typeof v === "object" && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => a.localeCompare(b))) : v,
  );
export const same = (a: unknown, b: unknown) => plain(a) === plain(b);
export const byKey = <T extends { key: number }>(list: T[]) => [...list].sort((a, b) => a.key - b.key);

export const keyTitle = (code: number, fn: boolean) => `${fn ? "Fn + " : ""}${NAMES.get(code)}`;

function useActionName(macros: Macro[]) {
  const { t } = useText();
  return (a: KeyAction): string => {
    switch (a.type) {
      case "key":
        return comboName(a, (code) => t("keys.unknown", { code }));
      case "media": {
        const known = MEDIA.find(([usage]) => usage === a.usage);
        return known ? t(known[1]) : t("button.media", { code: hex(a.usage) });
      }
      case "mouse":
        return t(`click.${a.click}`);
      case "disabled":
        return t("button.disabled");
      case "macro":
        return t("button.macro", { name: macros[a.index]?.name || t("macro.default", { n: a.index + 1 }) });
      case "other":
        return t("button.other", { code: a.raw.map(hex).join(" ") });
    }
  };
}

/** Чому зараз записати не можна. */
function blocked({ connection, details }: Device): Key | null {
  if (connection === "bluetooth") return "error.overBluetooth";
  return connection === "dongle" && details?.type === "keyboard" && !details.confirmed ? "keyboard.unconfirmed" : null;
}

/** Низ вкладки: усе вище - лише перегляд, у клавіатуру пише тільки "Застосувати". */
export function Foot(p: { device: Device; snapshot: Snapshot; write: WriteKind; /** Що сказати, коли все записано. */ stored?: Key; known: boolean; repeat?: boolean; saved: boolean; dirty: boolean; good?: boolean; cancel?(): void; change(again: boolean): Change; children?: ReactNode }) {
  const { t } = useText();
  const { send } = useChanges();
  const unsure = p.device.details?.type === "keyboard" && p.device.details.unsure.includes(p.write);
  // Непрочитаного програма не перезаписує. Після обірваного запису втрачати вже нічого.
  const ready = (p.known || unsure) && p.device.link === "ready" && !blocked(p.device) && p.snapshot.writes[p.device.device]?.state !== "pending" && p.good !== false;
  const fresh = p.saved && !p.dirty && !unsure;
  return (
    <div className="foot">
      <span>{t(fresh ? (p.stored ?? "keyboard.stored") : unsure && !p.dirty ? "keyboard.unsure" : "keyboard.draft")}</span>
      {p.children}
      {p.dirty && p.cancel && (
        <button className="key" onClick={p.cancel}>
          {t("action.cancel")}
        </button>
      )}
      {/* Призначень на самій клавіатурі не змінити, тож записувати те саме немає навіщо. */}
      {fresh && !p.repeat ? null : fresh ? (
        <button className="key" disabled={!ready} onClick={() => send(p.change(true))}>
          {t("keyboard.again")}
        </button>
      ) : (
        <button className="key main" disabled={!ready} onClick={() => send(p.change(false))}>
          {t("action.apply")}
        </button>
      )}
    </div>
  );
}

export interface Tab {
  device: Device;
  snapshot: Snapshot;
  d: KeyboardDetails;
}

/** Пауза між читаннями. Саме читання триває ще близько 20 мс, тож виходить шість разів за секунду. */
const LOOK = 140;
/** Після невдачі питаємо рідше. */
const LOOK_AGAIN = 1000;

/** Кольори, якими клавіатура світить зараз. Читаємо лише доти, доки на них дивляться. */
function useGlance(device: Device, on: boolean) {
  const { api } = useChanges();
  const [colors, setColors] = useState<Map<number, Rgb>>();
  const [error, setError] = useState<string>();
  const id = device.device;
  useEffect(() => {
    if (!on || !api) return;
    let gone = false;
    let timer: ReturnType<typeof setTimeout>;
    const look = async () => {
      let pause = LOOK;
      if (!document.hidden) {
        try {
          const all = await api.colors(id);
          if (gone) return;
          setColors(new Map(all.map((c) => [c.key, c.color])));
          setError(undefined);
        } catch (code) {
          if (gone) return;
          pause = LOOK_AGAIN;
          // Триває запис: останні кольори ще правдиві.
          if (code !== "wait") setError(String(code));
        }
      }
      timer = setTimeout(() => void look(), pause);
    };
    void look();
    return () => {
      gone = true;
      clearTimeout(timer);
      setColors(undefined);
      setError(undefined);
    };
  }, [api, id, on]);
  return { colors: error ? undefined : colors, error };
}

function Light({ device, snapshot, d, draft, edit }: Tab & { draft: Lighting | null; edit(l: Lighting | null): void }) {
  const { t } = useText();
  const saved = d.glow === "effect" ? d.effect : null;
  const now = draft ?? d.effect ?? LIGHT;
  const { send } = useChanges();
  const [asked, setAsked] = useState(false);
  const real = asked && device.connection === "cable" && device.link === "ready";
  const { colors, error } = useGlance(device, real);
  const set = (patch: Partial<Lighting>) => {
    // Чернетку видно лише в перегляді.
    setAsked(false);
    edit({ ...now, ...patch });
  };
  const effect = EFFECTS.find((e) => e.mode === now.mode)!;
  const { speed, colorful, direction } = effect.uses;
  const off = now.mode === 0;
  return (
    <>
      {real ? <KeyboardPicture colors={colors} smooth /> : <KeyboardPicture effect={now} />}
      <div className="look">
        <p className="hint" role={error ? "alert" : undefined}>
          {real ? t(error ? errorKey(error) : "light.now.hint") : t("keyboard.approximate")}
          {!real && <Unverified write="keyboardLight" />}
        </p>
        <button className="key" aria-pressed={real} disabled={device.connection !== "cable"} onClick={() => setAsked(!real)}>
          {t("light.now")}
        </button>
      </div>
      <div className="fx" role="group" aria-label={t("light.effect")}>
        {EFFECTS.map((e) => (
          <button
            key={e.mode}
            className="key"
            aria-pressed={e.mode === now.mode}
            // Tab проходить сітку за один крок, усередині ходять стрілками.
            tabIndex={e === (EFFECTS.find((x) => x.mode === now.mode) ?? EFFECTS[0]) ? 0 : -1}
            // Напрямок одного ефекту для іншого може нічого не значити.
            onClick={() => set({ mode: e.mode, direction: 0 })}
          >
            {t(e.name)}
          </button>
        ))}
      </div>
      <div className="cols">
        <Row label={t("light.brightness")}>
          <Range label={t("light.brightness")} max={5} value={now.brightness} disabled={off} onChange={(brightness) => set({ brightness })} />
        </Row>
        <Row label={t("light.color")}>
          <Colors label={t("light.color")} value={now.colorful ? null : now.color} disabled={!colorful} onChange={(color) => set({ color, colorful: false })} />
        </Row>
        <Row label={t("light.speed")}>
          <Range label={t("light.speed")} max={5} value={now.speed} disabled={!speed} onChange={(v) => set({ speed: v })} />
        </Row>
        <Row label={t("light.colorful")}>
          <Switch label={t("light.colorful")} on={colorful ? now.colorful : !off} disabled={!colorful} onChange={(v) => set({ colorful: v })} />
        </Row>
        <Row label={t("light.direction")}>
          {direction ? (
            <Segments
              label={t("light.direction")}
              value={String(now.direction)}
              options={DIRECTIONS[direction].map((v) => ({
                value: String(v),
                label: t(direction === "column" ? (v ? "light.up" : "light.down") : v ? "light.left" : "light.right"),
              }))}
              onChange={(v) => set({ direction: Number(v) })}
            />
          ) : (
            <span className="muted">{t("light.noDirection")}</span>
          )}
        </Row>
      </div>
      <Row label={t("light.side")} write="keyboardSide">
        <span className="muted">{d.side !== null && t(d.side ? "light.side.wasOn" : "light.side.wasOff")}</span>
        <span className="seg">
          {[true, false].map((on) => (
            <button
              key={String(on)}
              className="key"
              disabled={!d.recalled || blocked(device) !== null || snapshot.writes[device.device]?.state === "pending"}
              onClick={() => send({ type: "sideLight", on })}
            >
              {t(on ? "light.side.on" : "light.side.off")}
            </button>
          ))}
        </span>
      </Row>
      <p className="hint">{t("light.side.hint")}</p>
      {d.elsewhere && device.connection === "cable" && <p className="hint">{t("light.side.elsewhere")}</p>}
      <Foot
        device={device}
        snapshot={snapshot}
        write="keyboardLight"
        repeat
        known={d.recalled}
        saved={saved !== null}
        dirty={!same(now, saved)}
        cancel={draft ? () => edit(null) : undefined}
        change={(again) => ({ type: "lighting", lighting: now, again })}
      />
    </>
  );
}

const EMPTY: Paint = { colors: [], brightness: 5 };

function Painting({ device, snapshot, d, draft, edit }: Tab & { draft: Paint | null; edit(p: Paint | null): void }) {
  const { t } = useText();
  const [color, setColor] = useState<Rgb>([255, 0, 0]);
  const [erase, setErase] = useState(false);
  const saved = d.glow === "paint" ? d.paint : null;
  const now = draft ?? d.paint ?? EMPTY;
  const put = (colors: Paint["colors"]) => edit({ ...now, colors: byKey(colors) });
  const paint = (key: number) => {
    const rest = now.colors.filter((c) => c.key !== key);
    put(erase ? rest : [...rest, { key, color }]);
  };
  const dimmed = new Map(now.colors.map((c) => [c.key, c.color.map((v) => Math.round((v * now.brightness) / 5)) as Rgb]));
  return (
    <>
      <KeyboardPicture colors={dimmed} keys={{ label: (key) => t("paint.key", { key }), press: paint, paint: true }} />
      <p className="hint">
        {t("paint.hint")}
        <Unverified write="keyboardPaint" />
      </p>
      <div>
        <Row label={t("paint.brush")} first>
          <span className="seg items-center">
            <Colors
              label={t("light.color")}
              value={erase ? null : color}
              onChange={(c) => {
                setErase(false);
                setColor(c);
              }}
            />
            <button className="key" aria-pressed={erase} onClick={() => setErase(!erase)}>
              {t("paint.erase")}
            </button>
          </span>
        </Row>
        <Row label={t("paint.all")}>
          <span className="seg">
            <button className="key" disabled={erase} onClick={() => put(KEYS.map((k) => ({ key: k.code, color })))}>
              {t("paint.fill")}
            </button>
            <button className="key" disabled={now.colors.length === 0} onClick={() => put([])}>
              {t("paint.clear")}
            </button>
          </span>
        </Row>
        <Row label={t("light.brightness")}>
          <Range label={t("light.brightness")} max={5} value={now.brightness} onChange={(brightness) => edit({ ...now, brightness })} />
        </Row>
      </div>
      <Foot
        device={device}
        snapshot={snapshot}
        write="keyboardPaint"
        repeat
        known={d.recalled && d.paint !== null}
        saved={saved !== null}
        dirty={!same(now, saved)}
        cancel={draft ? () => edit(null) : undefined}
        change={(again) => ({ type: "paint", paint: now, again })}
      />
    </>
  );
}

type Layers = Record<Layer, KeyBind[] | null>;

function Keys({ device, snapshot, d, drafts, edit }: Tab & { drafts: Layers; edit(l: Layers): void }) {
  const { t } = useText();
  const name = useActionName(d.macros ?? []);
  const [layer, setLayer] = useState<Layer>("fn");
  const [key, setKey] = useState(0x2c);
  const [capturing, setCapturing] = useState(false);
  const saved = layer === "fn" ? d.fnLayer : d.base;
  const now = drafts[layer] ?? saved ?? [];
  const media = layer === "fn" ? FN_START.filter((m) => !now.some((b) => b.key === m.key)) : [];
  const set = (binds: KeyBind[] | null) => edit({ ...drafts, [layer]: binds && byKey(binds) });
  const action = now.find((b) => b.key === key)?.action;
  const put = (next?: KeyAction) => set([...now.filter((b) => b.key !== key), ...(next ? [{ key, action: next }] : [])]);
  const title = (code: number) => keyTitle(code, layer === "fn");
  // Макрос можна призначити, коли він уже в клавіатурі.
  const actions: KeyAction[] = [...ACTIONS, ...(d.macros ?? []).flatMap((m, index) => (m.steps.length ? [{ type: "macro" as const, index }] : []))];
  const at = action ? actions.findIndex((a) => same(a, action)) : -1;
  const write: WriteKind = layer === "fn" ? "keyboardFn" : "keyboardBase";
  return (
    <>
      <KeyboardPicture
        keys={{
          label: (k) => t("bind.key", { key: k }),
          press: (code) => {
            setKey(code);
            setCapturing(false);
          },
          selected: key,
          marked: new Set(now.map((b) => b.key)),
          off: FN,
        }}
      />
      {saved === null && <Note>{t("bind.unknown")}</Note>}
      <div>
        <Row label={t("bind.layer")} first write={write}>
          <Segments
            label={t("bind.layer")}
            value={layer}
            options={[
              { value: "base", label: t("bind.base") },
              { value: "fn", label: t("bind.fn") },
            ]}
            onChange={(l) => {
              setLayer(l);
              setCapturing(false);
            }}
          />
        </Row>
        <Row label={title(key)}>
          {capturing ? (
            <KeyCapture
              label={title(key)}
              cancel={() => setCapturing(false)}
              done={(keys) => {
                setCapturing(false);
                put({ type: "key", ...keys });
              }}
            />
          ) : (
            <Select
              label={title(key)}
              value={!action ? "default" : at < 0 ? "now" : String(at)}
              options={[
                { value: "default", label: t("bind.default") },
                ...(action && at < 0 ? [{ value: "now", label: name(action) }] : []),
                ...actions.map((a, i) => ({ value: String(i), label: name(a) })),
                { value: "keys", label: `${t("button.keys")}...` },
              ]}
              onChange={(v) => {
                if (v === "keys") setCapturing(true);
                else if (v !== "now") put(actions[Number(v)]);
              }}
            />
          )}
        </Row>
        {layer === "fn" && FN_TAKEN.has(key) && <Note>{t("bind.taken", { key: title(key) })}</Note>}
        <Row label={t("bind.list")}>
          <span className="value">{now.length ? now.map((b) => `${title(b.key)}: ${name(b.action)}`).join("; ") : t("bind.none")}</span>
        </Row>
      </div>
      <Foot
        device={device}
        snapshot={snapshot}
        write={write}
        repeat={device.connection === "dongle"}
        known={saved !== null}
        saved={saved !== null}
        dirty={saved === null || !same(byKey(now), byKey(saved))}
        cancel={drafts[layer] ? () => set(null) : undefined}
        change={(again) => ({ type: "keymap", layer, binds: byKey(now), again })}
      >
        {media.length > 0 && (
          <button className="key" onClick={() => set([...now, ...media])}>
            {t("bind.media")}
          </button>
        )}
        {now.length > 0 && (
          <button className="key" onClick={() => set([])}>
            {t("bind.reset")}
          </button>
        )}
      </Foot>
    </>
  );
}

/** Чернетки живуть тут, щоб перехід між вкладками їх не губив. `tab` - `null` на вкладці "Про пристрій". */
export function KeyboardTabs({ device, snapshot, set, tab }: { device: Device; snapshot: Snapshot; set: Setter; tab: KeyboardTab | null }) {
  const { t } = useText();
  const [light, setLight] = useState<Lighting | null>(null);
  const [paint, setPaint] = useState<Paint | null>(null);
  const [macros, setMacros] = useState<Macro[] | null>(null);
  const [options, setOptions] = useState<KeyboardOptions | null>(null);
  const [chosen, setChosen] = useState<Chosen | null>(null);
  const [layers, setLayers] = useState<Layers>({ base: null, fn: null });
  const d = device.details;
  // Чернетку робили поверх того, чого в клавіатурі вже немає: застосована, вона мовчки стерла б нове.
  const stored = d?.type === "keyboard" ? { light: plain(d.effect), paint: plain(d.paint), base: plain(d.base), fn: plain(d.fnLayer), macros: plain(d.macros), options: plain(d.options) } : null;
  const [seen, setSeen] = useState(stored);
  if (stored && !same(stored, seen)) {
    setSeen(stored);
    if (seen && stored.light !== seen.light) setLight(null);
    if (seen && stored.paint !== seen.paint) setPaint(null);
    if (seen && stored.macros !== seen.macros) setMacros(null);
    if (seen && stored.options !== seen.options) setOptions(null);
    if (seen && (stored.base !== seen.base || stored.fn !== seen.fn)) {
      setLayers((l) => ({ base: stored.base === seen.base ? l.base : null, fn: stored.fn === seen.fn ? l.fn : null }));
    }
  }
  if (d?.type !== "keyboard" || !tab) return null;
  const common = { device, snapshot, d };
  const why = blocked(device);
  return (
    <>
      {why && <Note>{t(why)}</Note>}
      {d.elsewhere && (tab === "light" || tab === "paint") && <Note>{t("keyboard.elsewhere")}</Note>}
      {(tab === "light" || tab === "paint") &&
        ([["keyboardLight", "tab.light"], ["keyboardPaint", "tab.paint"]] as const).map(
          ([kind, name]) => d.unsure.includes(kind) && <Note key={kind}>{t("keyboard.lost", { tab: t(name) })}</Note>,
        )}
      {tab === "light" && <Light {...common} draft={light} edit={setLight} />}
      {tab === "paint" && <Painting {...common} draft={paint} edit={setPaint} />}
      {tab === "macros" && <Macros {...common} draft={macros} edit={setMacros} />}
      {tab === "live" && <Live {...common} set={set} />}
      {tab === "screen" && <Screen {...common} chosen={chosen} choose={setChosen} />}
      {tab === "options" && (
        <Options
          {...common}
          draft={options}
          edit={setOptions}
          load={(b) => {
            setLight(b.lighting);
            setPaint(b.paint);
            setMacros(b.macros);
            setOptions(b.options);
            setLayers({ base: b.base, fn: b.fnLayer });
          }}
        />
      )}
      {tab === "keys" && <Keys {...common} drafts={layers} edit={setLayers} />}
    </>
  );
}

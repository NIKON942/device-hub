import { type ReactNode, useState } from "react";
import type { Change, ChromaDetails, ChromaEffect, ChromaMode, Device, KeyColor, Snapshot, WriteKind } from "../api";
import { useChanges } from "../changes";
import { Colors, Range, Row, Segments, Switch, Unverified } from "../components/controls";
import { HUNTSMAN, KeyboardPicture } from "../components/KeyboardPicture";
import type { Rgb } from "../effects";
import { useText } from "../i18n";
import { Foot } from "./Keyboard";

const MODES: ChromaMode[] = ["static", "breathing", "spectrum", "wave", "reactive", "starlight", "off"];
/** Найбільша швидкість ефекту. Решта її не має. */
const SPEEDS: Partial<Record<ChromaMode, number>> = { reactive: 4, starlight: 3 };
const SOME = ["random", "one", "two"] as const;
const FIRST: Rgb = [0, 255, 0];
const SECOND: Rgb = [0, 0, 255];

/** Ефект з усім, що йому потрібно, і без зайвого: інше клавіатура відхилила б. */
function fit(mode: ChromaMode, was: ChromaEffect): ChromaEffect {
  const colors = mode === "static" || mode === "reactive" ? [was.colors[0] ?? FIRST] : mode === "breathing" || mode === "starlight" ? was.colors : [];
  const fastest = SPEEDS[mode];
  return { mode, colors, speed: fastest ? Math.min(Math.max(was.speed, 1), fastest) : 0, direction: mode === "wave" ? was.direction : 0 };
}
const START: ChromaEffect = { mode: "static", colors: [FIRST], speed: 0, direction: 0 };

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
const byKey = (colors: KeyColor[]) => [...colors].sort((a, b) => a.key - b.key);

interface Tab {
  device: Device;
  snapshot: Snapshot;
  d: ChromaDetails;
}

function Light({ device, snapshot, d, draft, edit }: Tab & { draft: ChromaEffect | null; edit(e: ChromaEffect | null): void }) {
  const { t } = useText();
  const saved = d.glow === "effect" ? d.effect : null;
  const now = draft ?? d.effect ?? START;
  const fastest = SPEEDS[now.mode];
  const some = now.mode === "breathing" || now.mode === "starlight";
  const paint = (at: number, color: Rgb) => edit({ ...now, colors: now.colors.map((c, i) => (i === at ? color : c)) });
  const solid = now.mode === "static" ? new Map(HUNTSMAN.keys.map((k) => [k.code, now.colors[0]!])) : undefined;
  return (
    <>
      <KeyboardPicture board={HUNTSMAN} colors={solid} />
      <p className="hint">{t("chroma.ansi")}</p>
      <p className="hint">
        {t("chroma.unread")}
        <Unverified write="chromaEffect" />
      </p>
      <div className="fx" role="group" aria-label={t("light.effect")}>
        {MODES.map((mode) => (
          <button key={mode} className="key" aria-pressed={mode === now.mode} tabIndex={mode === now.mode ? 0 : -1} onClick={() => edit(fit(mode, now))}>
            {t(`chroma.${mode}`)}
          </button>
        ))}
      </div>
      <div>
        {some && (
          <Row label={t("chroma.colors")}>
            <Segments
              label={t("chroma.colors")}
              value={SOME[now.colors.length]!}
              options={SOME.map((value) => ({ value, label: t(`chroma.${value}`) }))}
              onChange={(v) => edit({ ...now, colors: [now.colors[0] ?? FIRST, now.colors[1] ?? SECOND].slice(0, SOME.indexOf(v)) })}
            />
          </Row>
        )}
        {now.colors.map((color, i) => (
          <Row key={i} label={t(i ? "chroma.second" : "light.color")}>
            <Colors label={t(i ? "chroma.second" : "light.color")} value={color} onChange={(c) => paint(i, c)} />
          </Row>
        ))}
        {fastest && (
          <Row label={t("light.speed")}>
            <Range label={t("light.speed")} min={1} max={fastest} value={now.speed} onChange={(speed) => edit({ ...now, speed })} />
          </Row>
        )}
        {now.mode === "wave" && (
          <Row label={t("light.direction")}>
            <Segments
              label={t("light.direction")}
              value={String(now.direction)}
              options={[
                { value: "0", label: t("chroma.forward") },
                { value: "1", label: t("chroma.back") },
              ]}
              onChange={(v) => edit({ ...now, direction: Number(v) })}
            />
          </Row>
        )}
      </div>
      <Foot
        device={device}
        snapshot={snapshot}
        write="chromaEffect"
        stored="chroma.stored"
        repeat
        known
        saved={saved !== null}
        dirty={!same(now, saved)}
        cancel={draft ? () => edit(null) : undefined}
        change={(again) => ({ type: "chromaEffect", effect: now, again })}
      />
    </>
  );
}

function Painting({ device, snapshot, d, draft, edit }: Tab & { draft: KeyColor[] | null; edit(p: KeyColor[] | null): void }) {
  const { t } = useText();
  const [color, setColor] = useState<Rgb>([255, 0, 0]);
  const [erase, setErase] = useState(false);
  const saved = d.glow === "paint" ? d.paint : null;
  const now = draft ?? d.paint ?? [];
  const press = (key: number) => {
    const rest = now.filter((c) => c.key !== key);
    edit(byKey(erase ? rest : [...rest, { key, color }]));
  };
  return (
    <>
      <KeyboardPicture board={HUNTSMAN} colors={new Map(now.map((c) => [c.key, c.color]))} keys={{ label: (key) => t("paint.key", { key }), press, paint: true }} />
      <p className="hint">{t("chroma.ansi")}</p>
      <p className="hint">
        {t("paint.hint")}
        <Unverified write="chromaPaint" />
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
            <button className="key" disabled={erase} onClick={() => edit(byKey(HUNTSMAN.keys.map((k) => ({ key: k.code, color }))))}>
              {t("paint.fill")}
            </button>
            <button className="key" disabled={now.length === 0} onClick={() => edit([])}>
              {t("paint.clear")}
            </button>
          </span>
        </Row>
      </div>
      <Foot
        device={device}
        snapshot={snapshot}
        write="chromaPaint"
        stored="chroma.shown"
        repeat
        known
        good={now.length > 0}
        saved={saved !== null}
        dirty={!same(now, saved ?? [])}
        cancel={draft ? () => edit(null) : undefined}
        change={(again) => ({ type: "chromaPaint", colors: now, again })}
      />
    </>
  );
}

/** Одне значення зі своєю кнопкою: це дві різні команди, і кожна питає згоди сама. */
function Single({ label, write, ready, change, children }: { label: string; write: WriteKind; ready: boolean; change: Change | null; children: ReactNode }) {
  const { t } = useText();
  const { send } = useChanges();
  return (
    <Row label={label} write={write}>
      <span className="seg items-center">
        {children}
        <button className="key" aria-label={`${t("action.apply")}: ${label}`} disabled={!ready || !change} onClick={() => change && send(change)}>
          {t("action.apply")}
        </button>
      </span>
    </Row>
  );
}

const percent = (level: number) => Math.round((level * 100) / 255);

interface Draft {
  level?: number;
  game?: boolean;
}

function Options({ device, snapshot, d, draft, edit }: Tab & { draft: Draft; edit(d: Draft): void }) {
  const { t } = useText();
  const ready = device.link === "ready" && snapshot.writes[device.device]?.state !== "pending";
  // Після запису чернетка збігається з прочитаним, і кнопка гасне сама.
  const level = draft.level ?? d.brightness;
  const game = draft.game ?? d.gameMode;
  return (
    <div>
      <Single label={`${t("light.brightness")}, %`} write="chromaBrightness" ready={ready} change={level === null || level === d.brightness ? null : { type: "chromaBrightness", level }}>
        {level === null ? (
          <span className="value">{t("about.unknown")}</span>
        ) : (
          <Range label={t("light.brightness")} max={100} value={percent(level)} onChange={(p) => edit({ ...draft, level: Math.round((p * 255) / 100) })} />
        )}
      </Single>
      <Single label={t("chroma.game")} write="chromaGame" ready={ready} change={game === null || game === d.gameMode ? null : { type: "chromaGame", on: game }}>
        {game === null ? <span className="value">{t("about.unknown")}</span> : <Switch label={t("chroma.game")} on={game} onChange={(on) => edit({ ...draft, game: on })} />}
      </Single>
      <p className="hint">{t("chroma.gameHint")}.</p>
    </div>
  );
}

/** Клавіатури Razer. Чернетки живуть тут, щоб перехід між вкладками їх не губив. */
export function ChromaTabs({ device, snapshot, tab }: { device: Device; snapshot: Snapshot; tab: string }) {
  const [light, setLight] = useState<ChromaEffect | null>(null);
  const [paint, setPaint] = useState<KeyColor[] | null>(null);
  const [options, setOptions] = useState<Draft>({});
  const d = device.details;
  if (d?.type !== "chroma") return null;
  const common = { device, snapshot, d };
  return (
    <>
      {tab === "light" && <Light {...common} draft={light} edit={setLight} />}
      {tab === "paint" && <Painting {...common} draft={paint} edit={setPaint} />}
      {tab === "options" && <Options {...common} draft={options} edit={setOptions} />}
    </>
  );
}

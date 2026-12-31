import { useEffect, useRef, useState } from "react";
import { useChanges } from "../changes";
import { Note, Range, Row } from "../components/controls";
import { useText } from "../i18n";
import { type Crop, draw, HEIGHT, MAX_FRAMES, open, render, size, type Source, WIDTH } from "../picture";
import { Foot, type Tab } from "./Keyboard";

const START: Crop = { zoom: 1, x: 0.5, y: 0.5 };
/** Повзунок масштабу: 0 - уся картинка, 25 - заповнює екран, 100 - учетверо ближче. */
const FILL = 25;
const zoomOf = (v: number) => (v <= FILL ? v / FILL : 1 + ((v - FILL) / (100 - FILL)) * 3);

export interface Chosen {
  source: Source;
  crop: Crop;
  /** Саме таку вже надіслано. */
  sent?: boolean;
}

/** Рухомий перегляд того самого, що піде на екран. */
function Preview({ source, crop, move }: Chosen & { move(dx: number, dy: number): void }) {
  const { t } = useText();
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const to = canvas.current?.getContext("2d");
    if (!to) return;
    let at = 0;
    let timer: ReturnType<typeof setTimeout>;
    const step = () => {
      const frame = source.frames[at]!;
      draw(to, source, frame.index, crop);
      at = (at + 1) % source.frames.length;
      if (source.frames.length > 1) timer = setTimeout(step, frame.delay);
    };
    step();
    return () => clearTimeout(timer);
  }, [source, crop]);
  return (
    <canvas
      ref={canvas}
      className="screen"
      width={WIDTH}
      height={HEIGHT}
      role="img"
      aria-label={t("screen.preview")}
      onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
      onPointerMove={(e) => e.buttons & 1 && move(e.movementX, e.movementY)}
    />
  );
}

export function Screen({ device, snapshot, d, chosen, choose }: Tab & { chosen: Chosen | null; choose(c: Chosen | null): void }) {
  const { t, number, date, time } = useText();
  const { send } = useChanges();
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [bad, setBad] = useState(false);
  const cable = device.connection === "cable";
  const progress = snapshot.progress[device.device];
  const written = !!chosen?.sent && snapshot.writes[device.device]?.state === "applied" && !!d.screen;
  const frames = chosen?.source.frames.length ?? 0;
  const take = async (file: File) => {
    setBusy(true);
    setBad(false);
    try {
      choose({ source: await open(file), crop: START });
    } catch {
      setBad(true);
    }
    setBusy(false);
  };
  const set = (patch: Partial<Crop>) => chosen && choose({ source: chosen.source, crop: { ...chosen.crop, ...patch } });
  const limit = (v: number) => Math.min(1, Math.max(0, v));
  const zoom = chosen ? (chosen.crop.zoom <= 1 ? chosen.crop.zoom * FILL : FILL + ((chosen.crop.zoom - 1) / 3) * (100 - FILL)) : FILL;
  return (
    <>
      {!cable && <Note>{t("screen.cable")}</Note>}
      {bad && <Note>{t("screen.bad")}</Note>}
      {d.unsure.includes("keyboardScreen") && progress === undefined && <Note>{t("screen.interrupted")}</Note>}
      <div className="panel">
        {chosen ? (
          <Preview
            {...chosen}
            move={(dx, dy) => {
              // Чим більше картинки за краєм, тим менша частка шляху за той самий рух миші.
              const { crop, source } = chosen;
              const scale = zoomOf(zoom) <= 1 ? 1 : crop.zoom;
              const cover = Math.max(WIDTH / source.width, HEIGHT / source.height) * scale;
              const [left, top] = [source.width * cover - WIDTH, source.height * cover - HEIGHT];
              set({ x: left > 1 ? limit(crop.x - dx / left) : crop.x, y: top > 1 ? limit(crop.y - dy / top) : crop.y });
            }}
          />
        ) : (
          <div className="screen" aria-hidden="true" />
        )}
        <div>
          <Row label={t("screen.picture")} first write="keyboardScreen">
            <button className="key" disabled={busy || progress !== undefined} onClick={() => input.current?.click()}>
              {t(busy ? "screen.reading" : "screen.choose")}
            </button>
          </Row>
          <input
            ref={input}
            type="file"
            accept="image/*"
            hidden
            aria-label={t("screen.choose")}
            onChange={(e) => {
              const file = e.target.files?.[0];
              e.target.value = "";
              if (file) void take(file);
            }}
          />
          <Row label={t("screen.zoom")}>
            <Range label={t("screen.zoom")} max={100} value={Math.round(zoom)} disabled={!chosen} onChange={(v) => set({ zoom: zoomOf(v) })} />
          </Row>
          <Row label={t("screen.x")}>
            <Range label={t("screen.x")} max={100} value={Math.round((chosen?.crop.x ?? 0.5) * 100)} disabled={!chosen} onChange={(v) => set({ x: v / 100 })} />
          </Row>
          <Row label={t("screen.y")}>
            <Range label={t("screen.y")} max={100} value={Math.round((chosen?.crop.y ?? 0.5) * 100)} disabled={!chosen} onChange={(v) => set({ y: v / 100 })} />
          </Row>
          <Row label={t("screen.size")}>
            <span className="value">
              {chosen
                ? t("screen.frames", { frames, all: MAX_FRAMES, size: number(Math.round(size(frames) / 1024)) })
                : d.screen
                  ? t("screen.written", { frames: d.screen.frames, time: `${date(d.screen.at)} ${time(d.screen.at)}` })
                  : t("screen.unknown")}
            </span>
          </Row>
          <Row label={t("clock.title")} write="keyboardClock">
            <button className="key" disabled={!d.confirmed || progress !== undefined} onClick={() => send({ type: "keyboardClock" })}>
              {t("clock.set")}
            </button>
          </Row>
        </div>
      </div>
      <p className="hint">
        {chosen && chosen.source.original !== frames && `${t("screen.cut", { n: chosen.source.original })} `}
        {t("screen.wear")} {t("clock.where")}
      </p>
      {progress !== undefined ? (
        <div className="foot">
          <span role="status">
            {t("screen.progress", { percent: progress })}
          </span>
          <span className="bar wide" aria-hidden="true">
            <i style={{ width: `${progress}%` }} />
          </span>
        </div>
      ) : (
        <Foot
          device={device}
          snapshot={snapshot}
          write="keyboardScreen"
          known
          repeat
          saved={written}
          dirty={!!chosen && !written}
          good={!!chosen && cable}
          cancel={chosen ? () => choose(null) : undefined}
          change={(again) => {
            choose({ ...chosen!, sent: true });
            return { type: "screen", picture: render(chosen!.source, chosen!.crop), again };
          }}
        />
      )}
    </>
  );
}

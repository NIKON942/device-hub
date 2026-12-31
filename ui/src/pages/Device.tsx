import { useState } from "react";
import type { Device, Snapshot } from "../api";
import { Battery, Level, LinkState, Note, Value } from "../components/controls";
import { BudsPicture, type Callout, Drawing, KeyboardPicture, MousePicture } from "../components/pictures";
import { errorKey, useText } from "../i18n";

/** Прочитані з пристрою значення рядками. `short` - найголовніше, для списку пристроїв. */
export function Facts({ device, short }: { device: Device; short?: boolean }) {
  const { t } = useText();
  const d = device.details;
  const unknown = t("about.unknown");
  switch (d?.type) {
    case "mouse": {
      const active = d.activeStage === null ? undefined : d.stages[d.activeStage];
      const dpi = d.dpi && (d.dpi.x === d.dpi.y ? d.dpi.x : `${d.dpi.x} x ${d.dpi.y}`);
      return (
        <>
          <Value label={t("mouse.dpi")} first={!short}>
            {dpi ?? unknown}
          </Value>
          {!short && (
            <Value label={active ? t("mouse.stagesActive", { dpi: active.x }) : t("mouse.stages")}>
              {d.stages.length === 0 && unknown}
              <span className="levels">
                {d.stages.map((s, i) => (i === d.activeStage ? <strong key={i}>{s.x}</strong> : <span key={i}>{s.x}</span>))}
              </span>
            </Value>
          )}
          <Value label={t("mouse.polling")}>{d.pollingHz ? t("mouse.hz", { hz: d.pollingHz }) : unknown}</Value>
        </>
      );
    }
    case "buds":
      return (
        <Value label={t("noise.title")} first={!short}>
          {d.noise ? t(`noise.${d.noise}`) : unknown}
        </Value>
      );
    case "keyboard":
      return (
        <Value label={t("keyboard.recognised")} first={!short}>
          {t(d.confirmed ? "keyboard.confirmed" : "keyboard.unconfirmed")}
        </Value>
      );
    default:
      return null;
  }
}

function Picture({ device, low }: { device: Device; low: number }) {
  const { t } = useText();
  if (device.kind === "mouse") return <Drawing picture={<MousePicture />} />;
  if (device.kind === "keyboard") return <Drawing picture={<KeyboardPicture />} />;
  const places = { left: [310, 56], right: [370, 56] } as const;
  const callouts = device.battery.flatMap((c): Callout[] => {
    if (c.part !== "left" && c.part !== "right") return [];
    const [x, y] = places[c.part];
    const children = <Level cell={c} low={low} plain />;
    return [{ side: c.part, top: 20, point: [x, y], label: t(`battery.${c.part}`), children }];
  });
  return <Drawing picture={<BudsPicture />} callouts={callouts} />;
}

export function DevicePage({ device, snapshot, refresh }: { device: Device; snapshot: Snapshot; refresh(): void }) {
  const { t, time } = useText();
  const [tab, setTab] = useState<"state" | "about">("state");
  const low = snapshot.settings.lowThresholds[0] ?? 0;
  const unknown = t("about.unknown");
  const read = device.readAt && t(device.link === "ready" ? "read.at" : "read.old", { time: time(device.readAt) });
  return (
    <>
      <div className="head">
        <h1>{device.model ?? t(`device.${device.kind}`)}</h1>
        <LinkState link={device.link} />
        <span className="right">
          <Battery device={device} low={low} />
        </span>
      </div>
      <div className="tabs" role="tablist">
        {(["state", "about"] as const).map((x) => (
          <button key={x} role="tab" aria-selected={tab === x} onClick={() => setTab(x)}>
            {t(`tab.${x}`)}
          </button>
        ))}
      </div>
      {snapshot.conflicts
        .filter((c) => c.kind === device.kind)
        .map((c) => (
          <Note key={c.name}>{t("conflict.text", { name: c.name })}</Note>
        ))}
      {device.error && <Note>{t(errorKey(device.error))}</Note>}
      {tab === "state" ? (
        <>
          <Picture device={device} low={low} />
          <div>
            <Facts device={device} />
          </div>
        </>
      ) : (
        <div>
          <Value label={t("about.model")} first>
            {device.model ?? unknown}
          </Value>
          <Value label={t("about.connection")}>{device.connection ? t(`connection.${device.connection}`) : unknown}</Value>
          <Value label={t("about.id")}>{device.id || unknown}</Value>
          <Value label={t("about.firmware")}>{device.firmware ?? unknown}</Value>
        </div>
      )}
      <div className="foot">
        <span>
          {read && `${read}. `}
          {device.link === "ready" && t("page.readOnly")}
        </span>
        <button className="key" onClick={refresh}>
          {t("action.refresh")}
        </button>
      </div>
    </>
  );
}

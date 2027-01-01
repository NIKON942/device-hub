import type { ChromaDetails, Device, DeviceId, KeyboardDetails, Snapshot } from "../api";
import { ChangesOf, type Send } from "../changes";
import { Battery, DeviceState, Refresh, Value } from "../components/controls";
import { Icon } from "../components/Icon";
import { EFFECTS } from "../effects";
import { errorKey, type Key, useText } from "../i18n";
import { isTested, modelOf } from "../models";
import { ConnectRow, NoiseRow } from "./Buds";
import { WriteNote } from "./Device";
import { DpiRow, PollingRow } from "./Mouse";

function lightName(d: KeyboardDetails | ChromaDetails): Key {
  if (d.glow === "paint") return "light.own";
  if (d.type === "chroma") return d.glow && d.effect ? `chroma.${d.effect.mode}` : "light.unknown";
  return EFFECTS.find((e) => d.glow && e.mode === d.effect?.mode)?.name ?? "light.unknown";
}

/** Найчастіше з кожного пристрою, щоб не відкривати його сторінку. */
function Quick({ device, snapshot }: { device: Device; snapshot: Snapshot }) {
  const { t } = useText();
  const d = device.details;
  return (
    <>
      {!d && device.error && <Value label={t(errorKey(device.error))}>{null}</Value>}
      <fieldset disabled={device.link !== "ready"}>
        {d?.type === "mouse" && device.connection !== "bluetooth" && (
          <>
            <DpiRow mouse={d} />
            <PollingRow mouse={d} />
          </>
        )}
        {d?.type === "buds" && <NoiseRow buds={d} />}
        {d?.type === "keyboard" && (
          <Value label={t("tab.light")}>{!d.confirmed && device.connection === "dongle" ? t("keyboard.unconfirmed") : t(lightName(d))}</Value>
        )}
        {d?.type === "chroma" && <Value label={t("tab.light")}>{t(lightName(d))}</Value>}
      </fieldset>
      {device.kind === "buds" && <ConnectRow device={device} snapshot={snapshot} />}
    </>
  );
}

export function Devices({ snapshot, open, send, refresh }: { snapshot: Snapshot; open(page: DeviceId): void; send: Send; refresh(): void }) {
  const { t } = useText();
  const low = snapshot.settings.lowThresholds[0] ?? 0;
  const groups = snapshot.devices.map((d) => {
    const name = d.model ?? modelOf(d.device)?.name ?? t(`device.${d.kind}`);
    const about = d.connection ? `${t(`device.${d.kind}`)}, ${t(`connection.${d.connection}`)}` : t(`device.${d.kind}`);
    return (
      <section key={d.device} className="group">
        <button onClick={() => open(d.device)} aria-label={t("action.openDevice", { name })}>
          <Icon name={d.kind} size={22} />
          <span>
            <strong>
              {name}
              {!isTested(d.device) && <small className="tag">{t("untested.short")}</small>}
            </strong>
            <small>{about}</small>
          </span>
          {(d.link !== "ready" || snapshot.writes[d.device]) && <DeviceState device={d} writes={snapshot.writes} />}
          <Battery device={d} low={low} />
        </button>
        <ChangesOf device={d} settings={snapshot.settings} send={send}>
          <Quick device={d} snapshot={snapshot} />
        </ChangesOf>
        <WriteNote device={d} snapshot={snapshot} />
      </section>
    );
  });
  return (
    <>
      <div className="head">
        <h1>{t("nav.devices")}</h1>
        <span className="right" />
        <Refresh devices={snapshot.devices} refresh={refresh} />
      </div>
      {groups}
    </>
  );
}

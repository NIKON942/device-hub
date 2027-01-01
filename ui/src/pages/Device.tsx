import { useState } from "react";
import type { Device, Snapshot } from "../api";
import { useChanges } from "../changes";
import { Battery, DeviceState, Note, Refresh, Tabs, Value } from "../components/controls";
import { HUNTSMAN, KeyboardPicture } from "../components/KeyboardPicture";
import { errorKey, type Key, useText } from "../i18n";
import { BudsLink, BudsSound, ConnectRow, type Setter } from "./Buds";
import { KEYBOARD_TABS, KeyboardTabs } from "./Keyboard";
import type { Pick } from "../components/Helpers";
import { isTested, modelOf } from "../models";
import { ChromaTabs } from "./Chroma";
import { WheelTab } from "./Wheel";
import { MouseButtons, MousePower } from "./Mouse";

const TABS = {
  chroma: ["light", "paint", "options", "about"],
  basic: ["about"],
  mouse: ["buttons", "power", "about"],
  buds: ["sound", "link", "about"],
  keyboard: ["light", "live", "paint", "keys", "macros", "screen", "options", "wheel", "about"],
} as const;
type Tab = (typeof TABS)[keyof typeof TABS][number];

/** Вкладки залежать від моделі: чого вона не вміє, того на сторінці немає. */
function look({ kind, device }: Device): keyof typeof TABS {
  if (kind !== "keyboard") return kind;
  return ({ razer: "chroma", logitech: "basic", aula: "keyboard", oppo: "keyboard" } as const)[modelOf(device)?.family ?? "aula"];
}

/** Попередження про останню невдалу зміну: що пішло не так, а значення на сторінці - те, що є в пристрої. */
export function WriteNote({ device, snapshot }: { device: Device; snapshot: Snapshot }) {
  const { t } = useText();
  const write = snapshot.writes[device.device];
  // Та сама причина вже показана як стан пристрою.
  if (write?.state !== "failed" || write.error === device.error) return null;
  return <Note>{`${t("write.failed")}. ${t(errorKey(write.error ?? ""))}`}</Note>;
}

function About({ device }: { device: Device }) {
  const { t } = useText();
  const unknown = t("about.unknown");
  const serial = device.details?.type === "mouse" ? device.details.serial : null;
  return (
    <div>
      <Value label={t("about.model")} first>
        {device.model ?? unknown}
      </Value>
      <Value label={t("about.connection")}>{device.connection ? t(`connection.${device.connection}`) : unknown}</Value>
      <Value label={t("about.id")}>{device.id || unknown}</Value>
      <Value label={t("about.firmware")}>{device.firmware ?? unknown}</Value>
      {device.details?.type === "keyboard" && (
        <Value label={t("keyboard.recognised")}>{t(device.details.confirmed ? "keyboard.confirmed" : "keyboard.unconfirmed")}</Value>
      )}
      {serial && <Value label={t("about.serial")}>{serial}</Value>}
    </div>
  );
}

function Content({ device, tab, snapshot, set, pick }: { device: Device; tab: Tab; snapshot: Snapshot; set: Setter; pick: Pick }) {
  const { t } = useText();
  const d = device.details;
  if (tab === "about") return <About device={device} />;
  if (tab === "link") return <BudsLink device={device} snapshot={snapshot} set={set} />;
  if (tab === "wheel") return <WheelTab snapshot={snapshot} set={set} />;
  // Через Bluetooth миша не віддає жодного налаштування.
  if (d?.type === "mouse" && device.connection === "bluetooth") return <Note>{t("error.overBluetooth")}</Note>;
  if (device.kind === "mouse" && device.link === "ready" && !d) return <Note>{t("read.settings")}</Note>;
  if (device.kind === "buds" && !d) return <ConnectRow device={device} snapshot={snapshot} first />;
  return (
    // Старі дані сонного пристрою видно, але змінити їх не можна.
    <fieldset disabled={device.link !== "ready"}>
      {d?.type === "mouse" && (tab === "power" ? <MousePower mouse={d} /> : <MouseButtons mouse={d} id={device.id} snapshot={snapshot} set={set} pick={pick} />)}
      {d?.type === "buds" && <BudsSound buds={d} />}
      {!d && look(device) === "keyboard" && <KeyboardPicture />}
      {!d && look(device) === "chroma" && <KeyboardPicture board={HUNTSMAN} />}
    </fieldset>
  );
}

const STORED: Record<keyof typeof TABS, Key> = { chroma: "chroma.where", basic: "basic.only", mouse: "mouse.stored", buds: "buds.stored", keyboard: "keyboard.where" };

export function DevicePage(p: { device: Device; snapshot: Snapshot; refresh(): void; set: Setter; pick: Pick }) {
  const { device, snapshot, refresh } = p;
  const { t, time } = useText();
  const { send, consents } = useChanges();
  const tabs: readonly Tab[] = TABS[look(device)];
  const [tab, setTab] = useState<Tab>(tabs[0]!);
  const low = snapshot.settings.lowThresholds[0] ?? 0;
  const ready = device.link === "ready";
  const d = device.details;
  const read = device.readAt && t(ready ? "read.at" : "read.old", { time: time(device.readAt) });
  return (
    <>
      <div className="head">
        <h1>{device.model ?? modelOf(device.device)?.name ?? t(`device.${device.kind}`)}</h1>
        <DeviceState device={device} writes={snapshot.writes} />
        <span className="right">
          <Battery device={device} low={low} />
        </span>
        <Refresh devices={[device]} refresh={refresh} />
      </div>
      {tabs.length > 1 && <Tabs value={tab} options={tabs.map((value) => ({ value, label: t(`tab.${value}`) }))} onChange={(v) => setTab(v)} />}
      {!isTested(device.device) && <Note>{t("untested.text")}</Note>}
      {snapshot.conflicts
        .filter((c) => c.family === modelOf(device.device)?.family)
        .map((c) => (
          <Note key={c.name}>{t("conflict.text", { name: c.name })}</Note>
        ))}
      {device.error && <Note>{t(errorKey(device.error))}</Note>}
      <WriteNote device={device} snapshot={snapshot} />
      <Content device={device} tab={tab} snapshot={snapshot} set={p.set} pick={p.pick} />
      {look(device) === "chroma" && (
        <fieldset disabled={!ready}>
          <ChromaTabs device={device} snapshot={snapshot} tab={tab} />
        </fieldset>
      )}
      {look(device) === "keyboard" && (
        <fieldset disabled={!ready}>
          <KeyboardTabs device={device} snapshot={snapshot} set={p.set} tab={KEYBOARD_TABS.find((x) => x === tab) ?? null} />
        </fieldset>
      )}
      <div className="foot" hidden={tab === "wheel" || ((d?.type === "keyboard" || (d?.type === "chroma" && tab !== "options")) && tab !== "about")}>
        <span>
          {ready && `${t(STORED[look(device)])}. `}
          {read && `${read}.`}
        </span>
        {ready && d?.type === "mouse" && d.buttons.length > 0 && consents.includes("mouseButton") && (
          <button className="key" onClick={() => send({ type: "restoreButtons" })}>
            {t("mouse.restore")}
          </button>
        )}
        {((ready && d?.type === "buds") || (device.kind === "buds" && snapshot.ringing)) && (
          <button className="key" onClick={() => send({ type: "find", on: !snapshot.ringing })}>
            {t(snapshot.ringing ? "buds.stopFind" : "buds.find")}
          </button>
        )}
      </div>
    </>
  );
}

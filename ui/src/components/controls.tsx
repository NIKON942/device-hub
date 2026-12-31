import type { ReactNode } from "react";
import type { Cell, Device, Link, Snapshot, WriteKind } from "../api";
import { useChanges } from "../changes";
import { type Key, useText } from "../i18n";
import { Icon, type IconName } from "./Icon";

interface RowProps {
  label: ReactNode;
  first?: boolean;
  /** Команда, якою змінюють це значення: доки пристрій її не підтвердив, поруч є позначка. */
  write?: WriteKind;
  children: ReactNode;
}

export function Row({ label, first, write, children }: RowProps) {
  return (
    <div className={first ? "row first" : "row"}>
      <span>
        {label}
        {write && <Unverified write={write} />}
      </span>
      {children}
    </div>
  );
}

export function Unverified({ write }: { write: WriteKind }) {
  const { t } = useText();
  const { consents } = useChanges();
  return consents.includes(write) ? null : <small className="tag">{t("write.unverified")}</small>;
}

/** Рядок лише з прочитаним значенням. */
export function Value({ label, first, children }: { label: ReactNode; first?: boolean; children: ReactNode }) {
  return (
    <Row label={label} first={first}>
      <span className="value">{children}</span>
    </Row>
  );
}

interface Choice<T> {
  value: T;
  label: string;
}

export function Segments<T extends string>(p: { label: string; value: T | null; options: Choice<T>[]; onChange(v: T): void }) {
  return (
    <div className="seg" role="group" aria-label={p.label}>
      {p.options.map((o) => (
        <button key={o.value} className="key" aria-pressed={o.value === p.value} onClick={() => o.value !== p.value && p.onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Select<T extends string>(p: { label: string; value: T; options: Choice<T>[]; onChange(v: T): void }) {
  return (
    <select className="key" aria-label={p.label} value={p.value} onChange={(e) => p.onChange(e.target.value as T)}>
      {p.options.map((o) => (
        <option key={o.value} value={o.value}>
          {o.label}
        </option>
      ))}
    </select>
  );
}

export function Switch(p: { label: string; on: boolean; onChange(on: boolean): void }) {
  return (
    <button className="switch" role="switch" aria-checked={p.on} aria-label={p.label} onClick={() => p.onChange(!p.on)}>
      <i />
    </button>
  );
}

const PARTS: Record<Cell["part"], Key | null> = {
  single: null,
  left: "battery.left",
  right: "battery.right",
  case: "battery.case",
};

export function Level({ cell, low, plain }: { cell: Cell; low: number; plain?: boolean }) {
  const { t } = useText();
  const part = plain ? null : PARTS[cell.part];
  const isLow = cell.percent <= low;
  return (
    <span className={isLow ? "level low" : "level"}>
      {part && t(part)}
      <span className="bar" aria-hidden="true">
        <i style={{ width: `${cell.percent}%` }} />
      </span>
      {t("battery.percent", { percent: cell.percent })}
      {cell.charging && <span className="muted">{t("battery.charging")}</span>}
      {isLow && <Icon name="alert" size={14} />}
      {isLow && <span className="sr-only">{t("battery.low")}</span>}
    </span>
  );
}

/** Заряд словами, якщо числа немає: 0% тут був би неправдою. */
export function Battery({ device, low }: { device: Device; low: number }) {
  const { t } = useText();
  if (device.battery.length > 0) {
    return (
      <span className="levels">
        {device.battery.map((c) => (
          <Level key={c.part} cell={c} low={low} />
        ))}
      </span>
    );
  }
  if (device.kind === "keyboard" && device.connection) {
    return <span className="muted">{t(device.connection === "cable" ? "battery.cable" : "battery.dongle")}</span>;
  }
  return <span className="muted">{device.link === "ready" ? t("battery.none") : null}</span>;
}

const LINKS: Record<Link, [string, IconName | null]> = {
  unknown: ["", null],
  ready: ["ok", "check"],
  asleep: ["warn", "moon"],
  absent: ["", "off"],
  failed: ["warn", "alert"],
};

export function LinkState({ link }: { link: Link }) {
  const { t } = useText();
  const [tone, icon] = LINKS[link];
  return (
    <span className={`state ${tone}`} role="status">
      {icon && <Icon name={icon} size={14} />}
      {t(`link.${link}`)}
    </span>
  );
}

/** Стан запису замість стану зв'язку, доки пристрій на зв'язку. Після невдачі подробиці - окремим рядком. */
export function DeviceState({ device, writes }: { device: Device; writes: Snapshot["writes"] }) {
  const { t } = useText();
  const write = writes[device.kind];
  if (!write || (write.state === "applied" && device.link !== "ready")) return <LinkState link={device.link} />;
  const [tone, icon, text]: [string, IconName, Key] = {
    pending: ["warn", "clock", "write.pending"] as const,
    applied: ["ok", "check", device.kind === "mouse" ? "write.applied.mouse" : "write.applied.buds"] as const,
    failed: ["warn", "alert", "write.failed"] as const,
  }[write.state] as [string, IconName, Key];
  return (
    <span className={`state ${tone}`} role="status">
      <Icon name={icon} size={14} />
      {t(text)}
    </span>
  );
}

export function Note({ children }: { children: ReactNode }) {
  return (
    <p className="note">
      <Icon name="alert" size={16} />
      <span>{children}</span>
    </p>
  );
}

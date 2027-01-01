import { type CSSProperties, type KeyboardEvent, type ReactNode, useEffect, useState } from "react";
import type { Cell, Device, Link, Snapshot, WriteKind } from "../api";
import { useChanges } from "../changes";
import { css, fromCss, type Rgb } from "../effects";
import { type Key, useText } from "../i18n";
import { modelOf } from "../models";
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

/** Кілька незалежних виборів. Порядок значень - як у `options`. */
export function Toggles<T extends string>(p: { label: string; value: T[]; options: Choice<T>[]; onChange(v: T[]): void }) {
  const flip = (v: T) => p.options.map((o) => o.value).filter((x) => p.value.includes(x) !== (x === v));
  return (
    <div className="seg flex-wrap" role="group" aria-label={p.label}>
      {p.options.map((o) => (
        <button key={o.value} className="key small" aria-pressed={p.value.includes(o.value)} onClick={() => p.onChange(flip(o.value))}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Tabs<T extends string>(p: { value: T; options: Choice<T>[]; onChange(v: T): void }) {
  return (
    <div className="tabs" role="tablist">
      {p.options.map((o) => (
        <button key={o.value} role="tab" tabIndex={o.value === p.value ? 0 : -1} aria-selected={o.value === p.value} onClick={() => p.onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** На закритому списку стрілка чи літера одразу вибрала б інше, а вибір часто пише в пристрій. Тому вони лише відкривають список. */
function openList(e: KeyboardEvent<HTMLSelectElement>) {
  const { key, ctrlKey, altKey, metaKey, currentTarget } = e;
  if (ctrlKey || altKey || metaKey || !(key.length === 1 || /^(Arrow|Page|Home|End)/.test(key))) return;
  e.preventDefault();
  try {
    currentTarget.showPicker();
  } catch {
    // Список лишається закритим: його відкриває й Alt зі стрілкою.
  }
}

export function Select<T extends string>(p: { label: string; value: T; options: Choice<T>[]; disabled?: boolean; onChange(v: T): void }) {
  return (
    <select className="key" aria-label={p.label} value={p.value} disabled={p.disabled} onKeyDown={openList} onChange={(e) => p.onChange(e.target.value as T)}>
      {p.options.map((o) => (
        <option key={o.value} value={o.value}>
          {o.label}
        </option>
      ))}
    </select>
  );
}

export function Switch(p: { label: string; on: boolean; disabled?: boolean; onChange(on: boolean): void }) {
  return (
    <button className="switch" role="switch" aria-checked={p.on} aria-label={p.label} disabled={p.disabled} onClick={() => p.onChange(!p.on)}>
      <i />
    </button>
  );
}

/** Від 0 до `max`. Лише змінює чернетку: у пристрій значення йде окремою кнопкою. */
export function Range(p: { label: string; min?: number; max: number; value: number; disabled?: boolean; onChange(v: number): void }) {
  return (
    <span className="range">
      <input
        type="range"
        min={p.min ?? 0}
        max={p.max}
        value={p.value}
        disabled={p.disabled}
        aria-label={p.label}
        style={{ "--at": `${((p.value - (p.min ?? 0)) / (p.max - (p.min ?? 0))) * 100}%` } as CSSProperties}
        onChange={(e) => p.onChange(e.target.valueAsNumber)}
      />
      <output>{p.value}</output>
    </span>
  );
}

/** Ті самі вісім кольорів, що й у самій клавіатурі (Fn + Tab), і довільний. */
const COLORS = ["#ff0000", "#ff8000", "#ffff00", "#00ff00", "#00ffff", "#0000ff", "#8000ff", "#ffffff"];

export function Colors(p: { label: string; value: Rgb | null; disabled?: boolean; onChange(c: Rgb): void }) {
  const { t } = useText();
  const now = p.value && css(p.value);
  return (
    <span className="colors" role="group" aria-label={p.label}>
      {COLORS.map((c) => (
        <button key={c} style={{ background: c }} aria-label={c} aria-pressed={c === now} disabled={p.disabled} onClick={() => p.onChange(fromCss(c))} />
      ))}
      <input
        type="color"
        aria-label={t("light.ownColor")}
        title={t("light.ownColor")}
        data-on={now !== null && !COLORS.includes(now)}
        value={now ?? "#808080"}
        disabled={p.disabled}
        onChange={(e) => p.onChange(fromCss(e.target.value))}
      />
    </span>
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
  const model = modelOf(device.device);
  if (model && !model.battery) return null;
  if (device.details?.type === "basic") return <span className="muted">{t("device.noBattery")}</span>;
  if (device.kind === "keyboard" && device.connection) {
    return <span className="muted">{t(device.connection === "cable" ? "battery.cable" : device.connection === "dongle" ? "battery.dongle" : "battery.none")}</span>;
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

/** Якщо відповіді так і не буде, клавіша не має лишитися вимкненою. */
const PATIENCE = 10_000;

/** Просить прочитати пристрої наново й каже, доки відповіді ще немає. */
export function Refresh({ devices, refresh }: { devices: Device[]; refresh(): void }) {
  const { t, time } = useText();
  const read = Math.max(0, ...devices.map((d) => d.readAt ?? 0));
  const [asked, setAsked] = useState<number>();
  // Чекаємо кожного: пам'ять клавіатури читається довше, ніж відповідає миша.
  const busy = asked !== undefined && devices.some((d) => d.link === "ready" && (d.readAt ?? 0) < asked);
  useEffect(() => {
    if (!busy) return;
    const timer = setTimeout(() => setAsked(undefined), PATIENCE);
    return () => clearTimeout(timer);
  }, [busy]);
  return (
    <button
      className="key"
      disabled={busy}
      title={read ? t("read.at", { time: time(read) }) : undefined}
      onClick={() => {
        // Час читання - у цілих секундах.
        setAsked(Math.floor(Date.now() / 1000));
        refresh();
      }}
    >
      {t(busy ? "action.refreshing" : "action.refresh")}
    </button>
  );
}

/** Стан запису замість стану зв'язку, доки пристрій на зв'язку. Після невдачі подробиці - окремим рядком. */
export function DeviceState({ device, writes }: { device: Device; writes: Snapshot["writes"] }) {
  const { t } = useText();
  const write = writes[device.device];
  if (!write || (write.state === "applied" && device.link !== "ready")) return <LinkState link={device.link} />;
  const [tone, icon, text]: [string, IconName, Key] = {
    pending: ["warn", "clock", "write.pending"] as const,
    applied: ["ok", "check", `write.applied.${device.kind}`] as const,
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

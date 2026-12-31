import type { Device, Snapshot } from "../api";
import { Battery, LinkState, Value } from "../components/controls";
import { Icon } from "../components/Icon";
import { errorKey, useText } from "../i18n";
import { Facts } from "./Device";

export function Devices({ snapshot, open }: { snapshot: Snapshot; open(page: Device["kind"]): void }) {
  const { t } = useText();
  const low = snapshot.settings.lowThresholds[0] ?? 0;
  return snapshot.devices.map((d) => {
    const name = d.model ?? t(`device.${d.kind}`);
    const about = d.connection ? `${t(`device.${d.kind}`)}, ${t(`connection.${d.connection}`)}` : t(`device.${d.kind}`);
    return (
      <section key={d.kind} className="group">
        <button onClick={() => open(d.kind)} aria-label={t("action.openDevice", { name })}>
          <Icon name={d.kind} size={22} />
          <span>
            <strong>{name}</strong>
            <small>{about}</small>
          </span>
          {d.link !== "ready" && <LinkState link={d.link} />}
          <Battery device={d} low={low} />
        </button>
        {d.details ? <Facts device={d} short /> : d.error && <Value label={t(errorKey(d.error))}>{null}</Value>}
      </section>
    );
  });
}

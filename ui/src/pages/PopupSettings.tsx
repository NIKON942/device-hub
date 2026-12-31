import { useEffect, useState } from "react";
import { type DeviceId, type Kind, type PopupButtons, type PopupData, type PopupDevice, kindOf } from "../api";
import { Switch, Toggles } from "../components/controls";
import { Icon } from "../components/Icon";
import { useText } from "../i18n";
import type { Props } from "./Settings";

/** Те саме, що `PopupDevice::choices` у Rust: зайве програма відкидає. */
const CHOICES: Record<Kind, { data: PopupData[]; buttons: PopupButtons[] }> = {
  mouse: { data: ["battery", "dpi", "polling", "connection"], buttons: ["dpi", "polling"] },
  buds: { data: ["battery", "noise", "equalizer", "connection"], buttons: ["noise", "connect"] },
  keyboard: { data: ["battery", "lighting", "connection"], buttons: [] },
};

export function PopupSettings({ snapshot, api, run }: Props) {
  const { t } = useText();
  const list = snapshot.settings.popup;
  const save = (popup: PopupDevice[]) => run(api.changeSettings({ popup }));
  const change = (id: DeviceId, patch: Partial<PopupDevice>) => save(list.map((d) => (d.device === id ? { ...d, ...patch } : d)));
  const move = (from: number, to: number) => {
    const next = [...list];
    next.splice(to, 0, ...next.splice(from, 1));
    save(next);
  };
  return (
    <>
      <div className="popup-set">
        <div>
          {list.map((d, i) => {
            const kind = kindOf(d.device);
            const device = t(`device.${kind}`);
            const { data, buttons } = CHOICES[kind];
            return (
              <section key={d.device} aria-label={device}>
                <div className="popup-head">
                  <Icon name={kind} />
                  <h2>{device}</h2>
                  <button className="key square" aria-label={t("popup.up", { device })} disabled={i === 0} onClick={() => move(i, i - 1)}>
                    <Icon name="up" size={14} />
                  </button>
                  <button
                    className="key square"
                    aria-label={t("popup.down", { device })}
                    disabled={i === list.length - 1}
                    onClick={() => move(i, i + 1)}
                  >
                    <Icon name="down" size={14} />
                  </button>
                  <Switch label={t("popup.show", { device })} on={d.shown} onChange={(shown) => change(d.device, { shown })} />
                </div>
                {d.shown && (
                  <dl>
                    <dt>{t("popup.data")}</dt>
                    <dd>
                      <Toggles
                        label={`${device}: ${t("popup.data")}`}
                        value={d.data}
                        options={data.map((value) => ({ value, label: t(`popup.data.${value}`) }))}
                        onChange={(next) => change(d.device, { data: next })}
                      />
                    </dd>
                    <dt>{t("popup.buttons")}</dt>
                    <dd>
                      {buttons.length ? (
                        <Toggles
                          label={`${device}: ${t("popup.buttons")}`}
                          value={d.buttons}
                          options={buttons.map((value) => ({ value, label: t(`popup.buttons.${value}`) }))}
                          onChange={(next) => change(d.device, { buttons: next })}
                        />
                      ) : (
                        <span className="muted">{t("popup.noButtons")}</span>
                      )}
                    </dd>
                  </dl>
                )}
              </section>
            );
          })}
        </div>
        <figure>
          <Picture snapshot={snapshot} api={api} />
          <figcaption>{t("popup.preview")}</figcaption>
        </figure>
      </div>
      <div className="foot">
        <span>{t("popup.hint")}</span>
        <button className="key" onClick={() => save([])}>
          {t("popup.reset")}
        </button>
      </div>
    </>
  );
}

/** Справжня панель, намальована програмою, а не схожа на неї копія. */
function Picture({ snapshot, api }: Pick<Props, "snapshot" | "api">) {
  const { t } = useText();
  const [url, setUrl] = useState<string>();
  useEffect(() => {
    let mine: string | undefined;
    let gone = false;
    void api.popupPicture(window.devicePixelRatio).then((bytes) => {
      if (gone || !bytes) return;
      mine = URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
      setUrl(mine);
    });
    return () => {
      gone = true;
      // Стару картинку прибираємо, коли на її місці вже нова.
      if (mine) setTimeout(URL.revokeObjectURL, 1000, mine);
    };
  }, [api, snapshot]);
  return url ? <img src={url} width={390} alt={t("popup.preview")} /> : null;
}

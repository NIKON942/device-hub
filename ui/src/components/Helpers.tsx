import type { ButtonState, Helper, Snapshot } from "../api";
import { useChanges } from "../changes";
import { freeKey, goodHelper, isHelpers, MAX_STEPS, NO_MACRO } from "../helpers";
import { type Key, useText } from "../i18n";
import type { Setter } from "../pages/Buds";
import { MacroEditor } from "./MacroEditor";
import { Note, Row, Switch } from "./controls";

/** Вікно вибору файлу. */
export type Pick = () => Promise<string | null>;
export type Draft = { helper: Helper; button: ButtonState["button"] | null };

export function useHelperName() {
  const { t } = useText();
  return ({ action }: Helper) =>
    action.type === "macro" ? t("helper.macro", { name: action.macro.name }) : t("helper.launch", { name: action.path.split(/[\\/]/).at(-1)! });
}

/** Нова дія на вільній клавіші F13-F24. `null` - усі зайнято. */
export function newHelper(snapshot: Snapshot, buttons: ButtonState[], type: "macro" | "launch", name: string): Helper | null {
  const key = freeKey(snapshot.settings, buttons, snapshot.helpersTaken);
  if (key === null) return null;
  return { key, action: type === "macro" ? { type, macro: { ...NO_MACRO, name } } : { type, path: "", args: "" } };
}

function Editor({ snapshot, set, pick, draft, edit }: { snapshot: Snapshot; set: Setter; pick: Pick; draft: Draft; edit(d: Draft | null): void }) {
  const { t } = useText();
  const { send } = useChanges();
  const { helpers } = snapshot.settings;
  const { helper, button } = draft;
  const { action } = helper;
  const put = (next: Helper["action"]) => edit({ ...draft, helper: { ...helper, action: next } });
  const save = () => {
    const known = helpers.list.some((h) => h.key === helper.key);
    const list = known ? helpers.list.map((h) => (h.key === helper.key ? helper : h)) : [...helpers.list, helper];
    // Кнопку міняємо лише тоді, коли дія вже збережена: інакше вона не робила б нічого.
    void set({ helpers: { ...helpers, list } }).then((saved) => {
      if (!saved) return;
      if (button) send({ type: "button", button, action: { type: "key", modifiers: 0, usage: helper.key } });
      edit(null);
    });
  };
  return (
    <>
      {button && <Row label={t("helper.for", { button: t(`mouse.button.${button}`) })}>{null}</Row>}
      {action.type === "macro" ? (
        <>
          <MacroEditor macro={action.macro} edit={(macro) => put({ ...action, macro })} />
          {action.macro.steps.length > 0 && !goodHelper(helper) && <Note>{t("helper.bad", { n: MAX_STEPS })}</Note>}
        </>
      ) : (
        <>
          <Row label={t("helper.path")}>
            <span className="seg">
              <input className="field wide" aria-label={t("helper.path")} value={action.path} onChange={(e) => put({ ...action, path: e.target.value })} />
              <button className="key" onClick={() => void pick().then((path) => path && put({ ...action, path }))}>
                {t("helper.browse")}
              </button>
            </span>
          </Row>
          <Row label={t("helper.args")}>
            <input className="field wide" aria-label={t("helper.args")} value={action.args} onChange={(e) => put({ ...action, args: e.target.value })} />
          </Row>
        </>
      )}
      <Row label={<span className="muted">{t(action.type === "macro" ? "helper.macroHint" : "helper.launchHint")}</span>}>
        <span className="seg">
          <button className="key" onClick={() => edit(null)}>
            {t("action.cancel")}
          </button>
          <button className="key main" disabled={!goodHelper(helper)} onClick={save}>
            {t(button ? "consent.write" : "helper.save")}
          </button>
        </span>
      </Row>
    </>
  );
}

/** Макроси й запуск програм: миша надсилає F13-F24, а решту робить запущена програма. */
export function Helpers({ snapshot, set, pick, buttons, draft, edit }: { snapshot: Snapshot; set: Setter; pick: Pick; buttons: ButtonState[]; draft: Draft | null; edit(d: Draft | null): void }) {
  const { t } = useText();
  const name = useHelperName();
  const { helpers } = snapshot.settings;
  if (!draft && helpers.list.length === 0) return null;
  const row = (h: Helper) => {
    const on = buttons.filter((b) => isHelpers(b.action, h)).map((b) => t(`mouse.button.${b.button}` as Key));
    return (
      <Row key={h.key} label={name(h)}>
        <span className="seg items-center">
          <span className="value">{on.length ? on.join(", ") : t("helper.unused")}</span>
          <button className="key" aria-label={`${t("helper.edit")}: ${name(h)}`} onClick={() => edit({ helper: h, button: null })}>
            {t("helper.edit")}
          </button>
          <button
            className="key"
            aria-label={`${t("macro.remove")}: ${name(h)}`}
            disabled={on.length > 0}
            onClick={() => set({ helpers: { ...helpers, list: helpers.list.filter((x) => x.key !== h.key) } })}
          >
            {t("macro.remove")}
          </button>
        </span>
      </Row>
    );
  };
  return (
    <section aria-label={t("helper.title")}>
      <Row label={t("helper.title")}>
        <span className="value">{t("helper.where")}</span>
      </Row>
      {draft ? (
        <Editor snapshot={snapshot} set={set} pick={pick} draft={draft} edit={edit} />
      ) : (
        <>
          {helpers.list.map(row)}
          {snapshot.launchFailed && <Note>{t("helper.lost")}</Note>}
          {snapshot.helpersTaken.length > 0 && <Note>{t("helper.taken")}</Note>}
          <Row label={t("helper.pause")}>
            <Switch label={t("helper.pause")} on={helpers.pauseFullscreen} onChange={(pauseFullscreen) => set({ helpers: { ...helpers, pauseFullscreen } })} />
          </Row>
        </>
      )}
    </section>
  );
}

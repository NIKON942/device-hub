import { useEffect, useState } from "react";
import type { Settings, Theme } from "../api";
import { Note, Row, Segments } from "../components/controls";
import { useText } from "../i18n";
import { allThemes, COLOR_NAMES, contrast, type Draft, isBuiltIn, PAIRS, READABLE, useSystemDark, windowTheme } from "../theme";
import type { Props } from "./Settings";

/** Поле налаштувань, яке вибирає тему. */
type Slot = "theme" | "lightTheme" | "darkTheme";

function useName() {
  const { t } = useText();
  return (theme: Theme) => (isBuiltIn(theme) ? t(`theme.${theme.id as "light"}`) : theme.name);
}

export function ThemeSettings({ snapshot, api, run, preview }: Props) {
  const { t } = useText();
  const systemDark = useSystemDark();
  const s = snapshot.settings;
  const [editing, setEditing] = useState<{ slot: Slot; theme: Theme }>();
  const save = (patch: Partial<Settings>) => run(api.changeSettings(patch));
  if (editing) {
    const { slot, theme } = editing;
    return (
      <Editor
        theme={theme}
        settings={s}
        preview={preview}
        close={() => setEditing(undefined)}
        save={(next) => {
          const others = s.themes.filter((x) => x.id !== next.id);
          const themes = others.length === s.themes.length ? [...others, next] : s.themes.map((x) => (x.id === next.id ? next : x));
          save({ themes, [slot]: next.id });
          setEditing(undefined);
        }}
      />
    );
  }
  const common = {
    settings: s,
    choose: (slot: Slot, id: string) => save({ [slot]: id }),
    edit: (slot: Slot, theme: Theme) => setEditing({ slot, theme }),
    remove: (theme: Theme) => save({ themes: s.themes.filter((x) => x.id !== theme.id) }),
  };
  const system = s.theme === "system";
  return (
    <>
      <Row label={t("settings.theme")} first>
        <Segments
          label={t("settings.theme")}
          value={system ? "system" : "one"}
          options={[
            { value: "system", label: t("theme.system") },
            { value: "one", label: t("theme.one") },
          ]}
          // Вікно лишається таким, яким є: одна тема - це та, що зараз на екрані.
          onChange={(v) => save({ theme: v === "system" ? "system" : windowTheme(s, systemDark).id })}
        />
      </Row>
      {system ? (
        <>
          <Group {...common} slot="lightTheme" title={t("theme.forLight")} themes={allThemes(s).filter((x) => !x.dark)} />
          <Group {...common} slot="darkTheme" title={t("theme.forDark")} themes={allThemes(s).filter((x) => x.dark)} />
        </>
      ) : (
        <Group {...common} slot="theme" title={t("theme.all")} themes={allThemes(s)} />
      )}
      <div className="foot">
        <span>{t("theme.where")}</span>
      </div>
    </>
  );
}

interface GroupProps {
  slot: Slot;
  title: string;
  themes: Theme[];
  settings: Settings;
  choose(slot: Slot, id: string): void;
  edit(slot: Slot, theme: Theme): void;
  remove(theme: Theme): void;
}

function Group({ slot, title, themes, settings, choose, edit, remove }: GroupProps) {
  const { t } = useText();
  const name = useName();
  const [sure, setSure] = useState<string>();
  const current = themes.find((x) => x.id === settings[slot]);
  return (
    <section aria-label={title}>
      <div className="row theme-head">
        <span className="label">{title}</span>
        {current && !isBuiltIn(current) && (
          <button className="key" onBlur={() => setSure(undefined)} onClick={() => (sure === current.id ? remove(current) : setSure(current.id))}>
            {t(sure === current.id ? "theme.removeSure" : "theme.remove", { name: current.name })}
          </button>
        )}
        {current && (
          <button className="key" onClick={() => edit(slot, current)}>
            {t(isBuiltIn(current) ? "theme.edit" : "theme.editOwn")}
          </button>
        )}
      </div>
      <div className="themes" role="group" aria-label={title}>
        {themes.map((x) => (
          <button key={x.id} aria-pressed={x === current} onClick={() => choose(slot, x.id)}>
            <Sample theme={x} />
            {name(x)}
          </button>
        ))}
      </div>
    </section>
  );
}

/** Маленьке вікно програми кольорами теми. */
function Sample({ theme: { colors: c } }: { theme: Theme }) {
  return (
    <svg viewBox="0 0 120 56" aria-hidden="true">
      <rect width="120" height="56" fill={c.bg} />
      <rect x="8" y="10" width="16" height="4" rx="2" fill={c.text} />
      <rect x="8" y="20" width="12" height="4" rx="2" fill={c.muted} />
      <path d="M36 0h84v56H30V6a6 6 0 0 1 6-6z" fill={c.panel} />
      <rect x="40" y="10" width="34" height="5" rx="2.5" fill={c.text} />
      <rect x="40" y="20" width="24" height="4" rx="2" fill={c.muted} />
      <path d="M40 30.5h72" stroke={c.line} />
      <rect x="40" y="39" width="22" height="11" rx="3" fill={c.edge} />
      <rect x="40" y="37" width="22" height="11" rx="3" fill={c.cap} />
      <rect x="67" y="38" width="22" height="11" rx="3" fill={c["accent-edge"]} />
      <rect x="67" y="37" width="22" height="11" rx="3" fill={c.accent} />
      <rect x="94" y="40" width="18" height="6" rx="3" fill={c.well} />
    </svg>
  );
}

const LONGEST_NAME = 40;

interface EditorProps {
  theme: Theme;
  settings: Settings;
  preview: Props["preview"];
  close(): void;
  save(theme: Theme): void;
}

/** Перегляд - саме вікно: кольори діють одразу, але зберігаються лише кнопкою. */
function Editor({ theme, settings, preview, close, save }: EditorProps) {
  const { t, number } = useText();
  const own = !isBuiltIn(theme);
  const base = useName()(theme);
  const [draft, setDraft] = useState<Draft>({ dark: theme.dark, colors: theme.colors });
  const [name, setName] = useState(own ? theme.name : t("theme.copy", { name: base }));
  useEffect(() => preview(draft), [preview, draft]);
  useEffect(() => () => preview(undefined), [preview]);
  const pale = PAIRS.map(([ink, back]) => ({ ink, back, value: contrast(draft.colors[ink], draft.colors[back]) })).filter(
    (p) => p.value < READABLE,
  );
  const named = name.trim();
  const fresh = () => {
    const used = settings.themes.map((x) => Number(/^own-(\d+)$/.exec(x.id)?.[1] ?? 0));
    return `own-${Math.max(0, ...used) + 1}`;
  };
  // Дві теми з однією назвою не розрізнити.
  const newName = own && named === theme.name ? t("theme.copy", { name: named }).slice(0, LONGEST_NAME) : named;
  return (
    <>
      <Row label={t("theme.name")} first>
        <input className="field wide" aria-label={t("theme.name")} value={name} maxLength={LONGEST_NAME} onChange={(e) => setName(e.target.value)} />
      </Row>
      <div className="cols">
        {COLOR_NAMES.map((c) => (
          <Row key={c} label={t(`color.${c}`)}>
            <span className="colors own">
              <code>{draft.colors[c]}</code>
              <input
                type="color"
                data-on="true"
                aria-label={t(`color.${c}`)}
                value={draft.colors[c]}
                onChange={(e) => setDraft({ ...draft, colors: { ...draft.colors, [c]: e.target.value } })}
              />
            </span>
          </Row>
        ))}
      </div>
      {pale.length > 0 && (
        <div role="status">
          <Note>
            {t("theme.pale")}{" "}
            {pale.map((p) => t("theme.pale.pair", { ink: t(`color.${p.ink}`), back: t(`color.${p.back}`), value: number(Math.floor(p.value * 10) / 10) })).join("; ")}
          </Note>
        </div>
      )}
      <div className="foot">
        <span>{t("theme.live")}</span>
        <button className="key" onClick={close}>
          {t("action.cancel")}
        </button>
        <button
          className={own ? "key" : "key main"}
          disabled={!named}
          onClick={() => save({ id: fresh(), name: newName, ...draft })}
        >
          {t("theme.saveNew")}
        </button>
        {own && (
          <button className="key main" disabled={!named} onClick={() => save({ id: theme.id, name: named, ...draft })}>
            {t("theme.save")}
          </button>
        )}
      </div>
    </>
  );
}

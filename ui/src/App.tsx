import { useCallback, useEffect, useRef, useState } from "react";
import { type Api, type Change, type Connection, type Kind, type Snapshot, writeKind } from "./api";
import { ChangesContext } from "./changes";
import { Ask } from "./components/Ask";
import { Note } from "./components/controls";
import { SideEdge } from "./components/SideEdge";
import { Icon, type IconName } from "./components/Icon";
import { type Key, LangContext, errorKey, translate } from "./i18n";
import { useKeys } from "./keys";
import { DevicePage } from "./pages/Device";
import { Devices } from "./pages/Devices";
import { SettingsPage } from "./pages/Settings";
import { type Draft, useDocument } from "./theme";

const PAGES = ["devices", "mouse", "buds", "keyboard", "settings"] as const;
type Page = (typeof PAGES)[number];

const toPage = (text: string): Page => PAGES.find((p) => p === text) ?? "devices";

const ICONS: Record<Page, IconName> = {
  devices: "home",
  mouse: "mouse",
  buds: "buds",
  keyboard: "keyboard",
  settings: "gear",
};
const NAMES: Record<Page, Key> = {
  devices: "nav.devices",
  mouse: "device.mouse",
  buds: "device.buds",
  keyboard: "device.keyboard",
  settings: "nav.settings",
};

/** Найменший заряд самого пристрою, без кейса: те саме число, що й у блоці. */
export function lowest(snapshot: Snapshot, kind: Kind): number | null {
  const cells = snapshot.devices.find((d) => d.kind === kind)?.battery.filter((c) => c.part !== "case") ?? [];
  return cells.length ? Math.min(...cells.map((c) => c.percent)) : null;
}

export function App({ api }: { api: Api }) {
  const [snapshot, setSnapshot] = useState<Snapshot>();
  const [page, setPage] = useState<Page>(() => toPage(location.hash.slice(1)));
  const [failure, setFailure] = useState<string>();
  /** Зміна, на яку чекаємо згоди. */
  const [asked, setAsked] = useState<{ change: Change; connection: Connection | null }>();
  /** Кольори, які власник підбирає просто зараз. */
  const [draft, setDraft] = useState<Draft>();
  /** Ширина бічної панелі, поки її тягнуть і доки не збережено. */
  const [width, setWidth] = useState<number>();
  const saved = snapshot?.settings.sideWidth;
  useEffect(() => setWidth(undefined), [saved]);
  const side = useRef<HTMLElement>(null);
  useDocument(snapshot?.settings, draft);

  useEffect(() => {
    // Відповіді можуть прийти не по черзі: показуємо лише найновішу.
    let last = 0;
    const load = async () => {
      const mine = ++last;
      const next = await api.snapshot();
      if (mine === last) setSnapshot(next);
    };
    const offChange = api.onChange(() => void load());
    const offPage = api.onPage((p) => {
      setAsked(undefined);
      setPage(toPage(p));
    });
    void load();
    return () => {
      last = Infinity;
      offChange();
      offPage();
    };
  }, [api]);

  const run = useCallback((command: Promise<void>) => {
    setFailure(undefined);
    command.catch((code: unknown) => setFailure(String(code)));
  }, []);

  const apply = useCallback(
    (change: Change, confirmed: boolean, connection: Connection | null) => {
      setFailure(undefined);
      setAsked(undefined);
      // Повернення початкових кнопок стирає нинішні, тому про нього питаємо завжди.
      if (change.type === "restoreButtons" && !confirmed) return setAsked({ change, connection });
      api.apply(change, confirmed, connection).catch((code: unknown) => (code === "consent" ? setAsked({ change, connection }) : setFailure(String(code))));
    },
    [api],
  );
  const devices = snapshot?.devices;
  const send = useCallback(
    (change: Change) => {
      const kind = writeKind(change);
      apply(change, false, devices?.find((d) => kind?.startsWith(d.kind))?.connection ?? null);
    },
    [apply, devices],
  );

  const show = (p: Page) => {
    setPage(p);
    setAsked(undefined);
    setFailure(undefined);
  };
  useKeys((index) => {
    const page = PAGES[index];
    if (!page) return false;
    show(page);
    // Те, на чому був фокус, зникає разом зі сторінкою.
    side.current?.querySelectorAll("button")[index]?.focus();
    return true;
  });

  if (!snapshot) return null;
  const lang = snapshot.settings.language;
  const device = snapshot.devices.find((d) => d.kind === page);

  const set = (patch: Parameters<Api["changeSettings"]>[0]) => run(api.changeSettings(patch));

  const link = (p: Page) => {
    const level = p === "devices" || p === "settings" ? null : lowest(snapshot, p);
    return (
      <button key={p} tabIndex={p === page ? 0 : -1} aria-keyshortcuts={`Control+${PAGES.indexOf(p) + 1}`} aria-current={p === page ? "page" : undefined} onClick={() => show(p)}>
        <Icon name={ICONS[p]} />
        <span>{translate(lang, NAMES[p])}</span>
        <small>{level !== null && translate(lang, "battery.percent", { percent: level })}</small>
      </button>
    );
  };

  return (
    <LangContext value={lang}>
      <ChangesContext value={{ send, consents: snapshot.settings.consents }}>
        <div className="app" style={{ gridTemplateColumns: `${width ?? saved}px 1fr` }}>
          <nav ref={side} className="side" aria-label={translate(lang, "nav.label")}>
            {PAGES.slice(0, 4).map(link)}
            <span className="flex-1" />
            {link("settings")}
          </nav>
          <SideEdge
            width={width ?? snapshot.settings.sideWidth}
            show={setWidth}
            save={(next) => {
              setWidth(next);
              if (next !== saved) set({ sideWidth: next });
            }}
          />
          <main className="page">
            {asked && <Ask {...asked} yes={() => apply(asked.change, true, asked.connection)} no={() => setAsked(undefined)} />}
            {failure && (
              <div role="alert">
                <Note>{translate(lang, errorKey(failure))}</Note>
              </div>
            )}
            {/* Поки питання відкрите, змінити те, про що питають, не можна. */}
            <div className="contents" inert={asked !== undefined}>
            {page === "devices" && <Devices snapshot={snapshot} open={show} />}
            {page === "settings" && <SettingsPage snapshot={snapshot} api={api} run={run} preview={setDraft} />}
            {device && <DevicePage key={device.kind} device={device} snapshot={snapshot} refresh={() => run(api.refresh())} set={set} />}
            </div>
          </main>
        </div>
      </ChangesContext>
    </LangContext>
  );
}

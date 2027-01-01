import { useCallback, useEffect, useRef, useState } from "react";
import { type Api, type Change, type Connection, type Device, type DeviceId, type Snapshot } from "./api";
import { lost } from "./backup";
import { ChangesOf } from "./changes";
import { Ask } from "./components/Ask";
import { Note } from "./components/controls";
import { SideEdge } from "./components/SideEdge";
import { Icon, type IconName } from "./components/Icon";
import { LangContext, errorKey, translate } from "./i18n";
import { useKeys } from "./keys";
import { nameOf } from "./models";
import { DevicePage } from "./pages/Device";
import { Devices } from "./pages/Devices";
import { SettingsPage } from "./pages/Settings";
import { type Draft, useDocument } from "./theme";

/** Сторінка пристрою зветься його ID. */
type Page = "devices" | "settings" | DeviceId;

const toPage = (text: string): Page => (text === "settings" || text.includes("/") ? (text as Page) : "devices");

/** Найменший заряд самого пристрою, без кейса: те саме число, що й у блоці. */
export function lowest(device: Device): number | null {
  const cells = device.battery.filter((c) => c.part !== "case");
  return cells.length ? Math.min(...cells.map((c) => c.percent)) : null;
}

export function App({ api }: { api: Api }) {
  const [snapshot, setSnapshot] = useState<Snapshot>();
  const [page, setPage] = useState<Page>(() => toPage(location.hash.slice(1)));
  const [failure, setFailure] = useState<string>();
  /** Зміна, на яку чекаємо згоди. */
  const [asked, setAsked] = useState<{ device: DeviceId; change: Change; connection: Connection | null }>();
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
    return command.then(
      () => true,
      (code: unknown) => {
        setFailure(String(code));
        return false;
      },
    );
  }, []);

  const apply = useCallback(
    (device: DeviceId, change: Change, confirmed: boolean, connection: Connection | null) => {
      setFailure(undefined);
      setAsked(undefined);
      // Повернення початкових кнопок і скидання стирають нинішнє, тому про них питаємо завжди.
      if ((change.type === "restoreButtons" || change.type === "resetKeyboard") && !confirmed) return setAsked({ device, change, connection });
      api.apply(device, change, confirmed, connection).catch((code: unknown) => (code === "consent" ? setAsked({ device, change, connection }) : setFailure(String(code))));
    },
    [api],
  );
  const send = useCallback((d: Device, change: Change) => apply(d.device, change, false, d.connection), [apply]);

  const show = (p: Page) => {
    setPage(p);
    setAsked(undefined);
    setFailure(undefined);
  };
  const pages: Page[] = ["devices", ...(snapshot?.devices.map((d) => d.device) ?? []), "settings"];
  useKeys((index) => {
    const page = pages[index];
    if (!page) return false;
    show(page);
    // Те, на чому був фокус, зникає разом зі сторінкою.
    side.current?.querySelectorAll("button")[index]?.focus();
    return true;
  });

  if (!snapshot) return null;
  const lang = snapshot.settings.language;
  const device = snapshot.devices.find((d) => d.device === page);

  const set = (patch: Parameters<Api["changeSettings"]>[0]) => run(api.changeSettings(patch));

  const link = (p: Page, icon: IconName, name: string, level: number | null = null) => {
    return (
      <button key={p} tabIndex={p === page ? 0 : -1} aria-keyshortcuts={`Control+${pages.indexOf(p) + 1}`} aria-current={p === page ? "page" : undefined} onClick={() => show(p)}>
        <Icon name={icon} />
        <span>{name}</span>
        <small>{level !== null && translate(lang, "battery.percent", { percent: level })}</small>
      </button>
    );
  };

  const resettable = snapshot?.devices.find((d) => d.device === asked?.device)?.details;
  return (
    <LangContext value={lang}>
        <div className="app" style={{ gridTemplateColumns: `${width ?? saved}px 1fr` }}>
          <nav ref={side} className="side" aria-label={translate(lang, "nav.label")}>
            {link("devices", "home", translate(lang, "nav.devices"))}
            {snapshot.devices.map((d) => link(d.device, d.kind, nameOf((key) => translate(lang, key), d.device, snapshot.devices.map((x) => x.device)), lowest(d)))}
            <span className="flex-1" />
            {link("settings", "gear", translate(lang, "nav.settings"))}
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
            {asked && <Ask {...asked} lost={resettable?.type === "keyboard" ? lost(resettable) : 0} yes={() => apply(asked.device, asked.change, true, asked.connection)} no={() => setAsked(undefined)} />}
            {failure && (
              <div role="alert">
                <Note>{translate(lang, errorKey(failure))}</Note>
              </div>
            )}
            {/* Поки питання відкрите, змінити те, про що питають, не можна. */}
            <div className="contents" inert={asked !== undefined}>
            {page === "devices" && <Devices snapshot={snapshot} open={show} send={send} refresh={() => void run(api.refresh())} />}
            {page === "settings" && <SettingsPage snapshot={snapshot} api={api} run={run} preview={setDraft} />}
            {device && (
                <ChangesOf device={device} settings={snapshot.settings} send={send} api={api}>
                  <DevicePage key={device.device} device={device} snapshot={snapshot} refresh={() => void run(api.refresh())} set={set} pick={api.pickProgram} />
                </ChangesOf>
              )}
            </div>
          </main>
        </div>
    </LangContext>
  );
}

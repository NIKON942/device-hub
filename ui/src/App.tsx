import { useCallback, useEffect, useState } from "react";
import type { Api, Kind, Snapshot } from "./api";
import { Note } from "./components/controls";
import { Icon, type IconName } from "./components/Icon";
import { type Key, LangContext, errorKey, translate } from "./i18n";
import { DevicePage } from "./pages/Device";
import { Devices } from "./pages/Devices";
import { SettingsPage } from "./pages/Settings";
import { useDocument } from "./theme";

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
  useDocument(snapshot?.settings.theme, snapshot?.settings.language);

  useEffect(() => {
    // Відповіді можуть прийти не по черзі: показуємо лише найновішу.
    let last = 0;
    const load = async () => {
      const mine = ++last;
      const next = await api.snapshot();
      if (mine === last) setSnapshot(next);
    };
    const offChange = api.onChange(() => void load());
    const offPage = api.onPage((p) => setPage(toPage(p)));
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

  if (!snapshot) return null;
  const lang = snapshot.settings.language;
  const device = snapshot.devices.find((d) => d.kind === page);

  const link = (p: Page) => {
    const level = p === "devices" || p === "settings" ? null : lowest(snapshot, p);
    return (
      <button key={p} aria-current={p === page ? "page" : undefined} onClick={() => setPage(p)}>
        <Icon name={ICONS[p]} />
        <span>{translate(lang, NAMES[p])}</span>
        <small>{level !== null && translate(lang, "battery.percent", { percent: level })}</small>
      </button>
    );
  };

  return (
    <LangContext value={lang}>
      <div className="app">
        <nav className="side" aria-label={translate(lang, "nav.label")}>
          {PAGES.slice(0, 4).map(link)}
          <span className="flex-1" />
          {link("settings")}
        </nav>
        <main className="page">
          {failure && (
            <div role="alert">
              <Note>{translate(lang, errorKey(failure))}</Note>
            </div>
          )}
          {page === "devices" && <Devices snapshot={snapshot} open={setPage} />}
          {page === "settings" && <SettingsPage snapshot={snapshot} api={api} run={run} />}
          {device && <DevicePage key={device.kind} device={device} snapshot={snapshot} refresh={() => run(api.refresh())} />}
        </main>
      </div>
    </LangContext>
  );
}

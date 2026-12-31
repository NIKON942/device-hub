// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App, lowest } from "./App";
import type { Api, Snapshot } from "./api";
import { demo } from "./demo";
import en from "../../locales/en.json";
import uk from "../../locales/uk.json";

let systemDark = false;
const listeners = new Set<() => void>();

beforeEach(() => {
  systemDark = false;
  location.hash = "";
  vi.stubGlobal("matchMedia", () => ({
    get matches() {
      return systemDark;
    },
    addEventListener: (_: string, call: () => void) => listeners.add(call),
    removeEventListener: (_: string, call: () => void) => listeners.delete(call),
  }));
});
afterEach(cleanup);

const start = async (api: Api = demo()) => {
  render(<App api={api} />);
  await screen.findByRole("navigation");
  return api;
};
const go = (name: string) => fireEvent.click(within(screen.getByRole("navigation")).getByText(name));

test("три пристрої на головній сторінці", async () => {
  await start();
  for (const name of ["DeathAdder V2 X HyperSpeed", "OPPO Enco Air2 Pro", "AULA S75 Pro"]) {
    expect(screen.getByText(name)).toBeTruthy();
  }
  expect(screen.getByText(uk["battery.cable"])).toBeTruthy();
});

test("у меню найменший заряд без кейса", async () => {
  const snapshot = await demo().snapshot();
  expect([lowest(snapshot, "buds"), lowest(snapshot, "mouse"), lowest(snapshot, "keyboard")]).toEqual([75, 64, null]);
});

test("мова змінюється одразу, без перезапуску", async () => {
  await start();
  go(uk["nav.settings"]);
  fireEvent.click(screen.getByText("English"));
  expect(await screen.findByText(en["settings.autostart"])).toBeTruthy();
  expect(document.documentElement.lang).toBe("en");
});

test("тема: як у системі, зі зміною на льоту, та вибрана вручну", async () => {
  await start();
  const theme = () => document.documentElement.dataset.theme;
  await waitFor(() => expect(theme()).toBe("light"));
  systemDark = true;
  listeners.forEach((call) => call());
  await waitFor(() => expect(theme()).toBe("dark"));
  go(uk["nav.settings"]);
  fireEvent.click(screen.getByText(uk["settings.theme.light"]));
  await waitFor(() => expect(theme()).toBe("light"));
});

test("від'єднаний пристрій пояснює, що робити, а повернений показує дані", async () => {
  const api = await start(demo({ sim: { mouse: "absent", buds: "ready", keyboard: "ready" } }));
  go(uk["device.mouse"]);
  expect(await screen.findByText(uk["error.notFound"])).toBeTruthy();
  expect(screen.queryByText("0%")).toBeNull();
  await api.setScenario("mouse", "ready");
  expect(await screen.findByText(uk["link.ready"])).toBeTruthy();
  expect(screen.queryByText(uk["error.notFound"])).toBeNull();
});

test("сонний пристрій лишає останні дані й час", async () => {
  await start(demo({ sim: { mouse: "asleep", buds: "ready", keyboard: "ready" } }));
  go(uk["device.mouse"]);
  expect(screen.getByText(uk["link.asleep"])).toBeTruthy();
  expect(screen.getByText(/Останні відомі дані, \d\d:\d\d/)).toBeTruthy();
});

test("попередження про конфліктну програму лише на її пристрої", async () => {
  await start(demo({ conflicts: [{ kind: "mouse", name: "Razer Synapse" }] }));
  go(uk["device.mouse"]);
  expect(screen.getByText(/Запущено Razer Synapse/)).toBeTruthy();
  go(uk["device.buds"]);
  expect(screen.queryByText(/Запущено Razer Synapse/)).toBeNull();
});

test("невдала зміна показує помилку словами", async () => {
  await start({ ...demo(), setAutostart: () => Promise.reject("autostart") });
  go(uk["nav.settings"]);
  fireEvent.click(screen.getByRole("switch", { name: uk["settings.autostart"] }));
  expect((await screen.findByRole("alert")).textContent).toBe(uk["error.autostart"]);
});

test("стара відповідь не затирає новішу", async () => {
  const api = demo();
  const first = await api.snapshot();
  const waiting: ((s: Snapshot) => void)[] = [];
  let changed = () => {};
  render(
    <App
      api={{
        ...api,
        snapshot: () => new Promise((resolve) => waiting.push(resolve)),
        onChange: (call) => {
          changed = call;
          return () => {};
        },
      }}
    />,
  );
  changed();
  waiting[1]!({ ...first, settings: { ...first.settings, language: "en" } });
  await screen.findByText(en["nav.devices"]);
  waiting[0]!(first);
  await Promise.resolve();
  expect(screen.getByText(en["nav.devices"])).toBeTruthy();
});

test("пакети перекладу мають однакові ключі", () => {
  expect(Object.keys(en).sort()).toEqual(Object.keys(uk).sort());
});

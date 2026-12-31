// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App, lowest } from "./App";
import type { Api, Snapshot } from "./api";
import { demo } from "./demo";
import { combo, comboName, fitsHotkey } from "./hid";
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

const tab = (name: string) => fireEvent.click(screen.getByRole("tab", { name }));
const choose = (label: string, option: string) => {
  const select = screen.getByRole<HTMLSelectElement>("combobox", { name: label });
  const value = within(select).getByRole<HTMLOptionElement>("option", { name: option }).value;
  fireEvent.change(select, { target: { value } });
};
const chosen = (label: string) =>
  screen.getByRole<HTMLSelectElement>("combobox", { name: label }).selectedOptions[0]!.textContent;

test("перший запис питає, показує стан і знімає позначку «не перевірено»", async () => {
  const api = await start();
  const apply = vi.spyOn(api, "apply");
  go(uk["device.mouse"]);
  const marks = screen.getAllByText(uk["write.unverified"]).length;
  const wanted = screen.getByRole("button", { name: "500 Гц" });
  fireEvent.click(wanted);
  const ask = await screen.findByRole("alertdialog");
  expect(ask.textContent).toContain(uk["kind.mousePolling"]);
  expect(document.activeElement?.textContent).toBe(uk["action.cancel"]);
  // Доки згоди немає, показуємо те, що є в миші.
  expect(wanted.getAttribute("aria-pressed")).toBe("false");
  fireEvent.click(within(ask).getByText(uk["consent.write"]));
  expect(await screen.findByText(uk["write.applied.mouse"])).toBeTruthy();
  expect(wanted.getAttribute("aria-pressed")).toBe("true");
  expect(screen.getAllByText(uk["write.unverified"])).toHaveLength(marks - 1);
  expect(apply.mock.calls.map(([, confirmed]) => confirmed)).toEqual([false, true]);
});

test("скасоване питання нічого не надсилає", async () => {
  const api = await start(demo({ settings: { ...(await demo().snapshot()).settings, consents: ["mouseButton"] } }));
  const apply = vi.spyOn(api, "apply");
  go(uk["device.mouse"]);
  fireEvent.click(screen.getByText(uk["mouse.restore"]));
  // Про повернення кнопок питаємо ще до звернення до програми.
  expect(apply).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText(uk["action.cancel"]));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(apply).not.toHaveBeenCalled();
});

test("кнопку миші можна призначити комбінацією клавіш", async () => {
  await start(demo({ settings: { ...(await demo().snapshot()).settings, consents: ["mouseButton"] } }));
  go(uk["device.mouse"]);
  expect(screen.getAllByRole("combobox")).toHaveLength(8);
  expect(chosen(uk["mouse.button.forward"])).toBe("Ctrl + Shift + M");
  choose(uk["mouse.button.back"], `${uk["button.keys"]}...`);
  const wait = screen.getByText(uk["keys.press"]);
  fireEvent.keyDown(wait, { code: "ControlLeft", ctrlKey: true });
  fireEvent.keyDown(wait, { code: "KeyK", ctrlKey: true, altKey: true });
  await waitFor(() => expect(chosen(uk["mouse.button.back"])).toBe("Ctrl + Alt + K"));
});

test("рівні DPI: X та Y окремо, поза межами записати не можна", async () => {
  await start(demo({ settings: { ...(await demo().snapshot()).settings, consents: ["mouseStages"] } }));
  go(uk["device.mouse"]);
  fireEvent.click(screen.getByRole("button", { name: uk["mouse.editStages"] }));
  const y = screen.getByLabelText("Рівень 3, Y");
  const save = screen.getByRole<HTMLButtonElement>("button", { name: uk["consent.write"] });
  for (const bad of ["99", "14001", "", "800.5"]) {
    fireEvent.change(y, { target: { value: bad } });
    expect(save.disabled).toBe(true);
  }
  fireEvent.change(y, { target: { value: "900" } });
  fireEvent.click(screen.getByRole("button", { name: "Прибрати рівень 1" }));
  fireEvent.click(save);
  // Активним лишився той самий рівень, хоча його місце змінилося.
  const now = await screen.findByRole("button", { name: "1600 x 900" });
  expect(now.getAttribute("aria-pressed")).toBe("true");
  expect(screen.queryByRole("button", { name: "400" })).toBeNull();
});

test("навушники: жест, режим і відмова словами", async () => {
  const settings = { ...(await demo().snapshot()).settings, consents: ["budsNoise", "budsGesture"] as const };
  const api = await start(demo({ settings: { ...settings, consents: [...settings.consents] } }));
  go(uk["device.buds"]);
  choose(uk["gesture.left.triple"], uk["tap.assistant"]);
  await waitFor(() => expect(chosen(uk["gesture.left.triple"])).toBe(uk["tap.assistant"]));
  await api.setScenario("buds", "refusing");
  const group = screen.getByRole("group", { name: uk["noise.title"] });
  const off = within(group).getByText(uk["noise.off"]);
  fireEvent.click(off);
  expect(await screen.findByText(new RegExp(uk["error.notWorn"]))).toBeTruthy();
  expect(off.getAttribute("aria-pressed")).toBe("false");
});

test("гучний звук пошуку питає щоразу, а вимикається одразу", async () => {
  await start();
  go(uk["device.buds"]);
  for (let i = 0; i < 2; i++) {
    fireEvent.click(screen.getByText(uk["buds.find"]));
    expect((await screen.findByRole("alertdialog")).textContent).toContain(uk["consent.find"]);
    fireEvent.click(screen.getByText(uk["consent.find.yes"]));
    fireEvent.click(await screen.findByText(uk["buds.stopFind"]));
    await screen.findByText(uk["buds.find"]);
  }
});

test("навушники під'єднуються і з головної, і зі своєї сторінки", async () => {
  await start(demo({ sim: { mouse: "ready", buds: "absent", keyboard: "ready" } }));
  fireEvent.click(screen.getByRole("button", { name: uk["buds.connect"] }));
  fireEvent.click(await screen.findByRole("button", { name: uk["buds.disconnect"] }));
  go(uk["device.buds"]);
  expect(await screen.findByRole("button", { name: uk["buds.connect"] })).toBeTruthy();
});

test("сонну мишу видно, але змінити не можна", async () => {
  await start(demo({ sim: { mouse: "asleep", buds: "ready", keyboard: "ready" } }));
  go(uk["device.mouse"]);
  expect(screen.getByRole("button", { name: "500 Гц" }).matches(":disabled")).toBe(true);
  expect(screen.queryByText(uk["mouse.restore"])).toBeNull();
});

test("гаряча клавіша без Ctrl, Alt чи Win не зберігається", async () => {
  await start();
  go(uk["device.buds"]);
  tab(uk["tab.link"]);
  const press = (keys: object) => {
    fireEvent.click(screen.getByRole("button", { name: uk["hotkey.connect"] }));
    fireEvent.keyDown(screen.getByText(uk["keys.press"]), keys);
  };
  press({ code: "KeyB", shiftKey: true });
  expect(screen.getByText(uk["hotkey.bad"])).toBeTruthy();
  press({ code: "KeyB", ctrlKey: true, altKey: true });
  expect(await screen.findByText("Ctrl + Alt + B")).toBeTruthy();
});

test("коди клавіш за таблицею HID", () => {
  const press = (code: string, extra = {}) =>
    combo({ code, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, ...extra });
  const usage = (code: string) => press(code)?.usage;
  expect(["KeyA", "KeyZ", "Digit1", "Digit0", "F1", "F12", "F13", "F24"].map(usage)).toEqual([
    0x04, 0x1d, 0x1e, 0x27, 0x3a, 0x45, 0x68, 0x73,
  ]);
  expect(press("ShiftLeft", { shiftKey: true })).toBeNull();
  expect(press("Space", { shiftKey: true, metaKey: true })).toEqual({ modifiers: 10, usage: 0x2c });
  // Праві модифікатори (біти 4-7) називаються так само.
  expect(comboName({ modifiers: 0x40, usage: 0x99 }, (c) => `код ${c}`)).toBe("Alt + код 99");
  expect([press("F13")!, press("F5")!, press("Enter", { ctrlKey: true })!].map(fitsHotkey)).toEqual([true, false, false]);
});

test("пакети перекладу мають однакові ключі", () => {
  expect(Object.keys(en).sort()).toEqual(Object.keys(uk).sort());
});

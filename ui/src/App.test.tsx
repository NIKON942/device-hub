// @vitest-environment jsdom
import { freeKey, goodHelper } from "./helpers";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App, lowest } from "./App";
import type { Api, KeyboardDetails, Kind, Settings, Snapshot, UpdateStage, WriteKind } from "./api";
import { mouseLayout } from "./components/pictures";
import { demo, IDS, scenarios } from "./demo";
import { EFFECTS, FN_TAKEN, frame, KEYS } from "./effects";
import { combo, comboName, fitsHotkey } from "./hid";
import { neighbour } from "./keys";
import { exported, fitting, imported, lost, pending } from "./backup";
import { fit, place, rgb565, size } from "./picture";
import { bytes, fromPresses, isSound, move, remove, replaceKey } from "./macros";
import ice from "../../themes/ice.json";
import lilac from "../../themes/lilac.json";
import moss from "../../themes/light.json";
import night from "../../themes/night.json";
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
/** Згоди на звичайні записи одного пристрою. */
const allowed = (kind: Kind, ...main: WriteKind[]): Settings["consents"] => ({ [IDS[kind]]: { main, dongle: [] } });
const go = (name: string) => fireEvent.click(within(screen.getByRole("navigation")).getByText(name));

test("три пристрої на головній сторінці", async () => {
  await start();
  for (const name of ["DeathAdder V2 X HyperSpeed", "OPPO Enco Air2 Pro", "AULA S75 Pro"]) {
    expect(screen.getByText(name)).toBeTruthy();
  }
  expect(screen.getByText(uk["battery.cable"])).toBeTruthy();
});

const FIVE = { huntsman: "ready", k235: "ready" } as const;

test("п'ять пристроїв: клавіатури звуться моделями, неперевірені позначено", async () => {
  await start(demo({ sim: scenarios(FIVE) }));
  const nav = within(screen.getByRole("navigation"));
  for (const name of [uk["device.mouse"], uk["device.buds"], "S75 Pro", "Huntsman Mini", "K235"]) expect(nav.getByText(name)).toBeTruthy();
  expect(nav.queryByText(uk["device.keyboard"])).toBeNull();
  expect(screen.getAllByText(uk["untested.short"])).toHaveLength(2);
  for (const [name, count] of [["S75 Pro", 0], ["Huntsman Mini", 1], ["K235", 1]] as const) {
    go(name);
    expect(screen.queryAllByText(uk["untested.text"])).toHaveLength(count);
  }
});

test("оновити стан можна з кожної сторінки й вкладки", async () => {
  const api = demo();
  const refresh = vi.spyOn(api, "refresh");
  await start(api);
  // Останнє читання було давно.
  const later = Date.now() + 60_000;
  const clock = vi.spyOn(Date, "now").mockReturnValue(later);
  const press = () => {
    const before = refresh.mock.calls.length;
    fireEvent.click(screen.getByRole("button", { name: uk["action.refresh"] }));
    expect(refresh).toHaveBeenCalledTimes(before + 1);
    expect(screen.getByRole("button", { name: uk["action.refreshing"] }).matches(":disabled")).toBe(true);
  };
  press();
  go(uk["device.keyboard"]);
  press();
  await screen.findByRole("button", { name: uk["action.refresh"] }, { timeout: 4000 });
  for (const name of ["tab.paint", "tab.screen", "tab.wheel", "tab.about"] as const) {
    tab(uk[name]);
    expect(screen.getAllByRole("button", { name: uk["action.refresh"] })).toHaveLength(1);
  }
  clock.mockRestore();
});

test("K235: лише читання, без заряду так і сказано", async () => {
  const api = demo({ sim: scenarios(FIVE) });
  const { devices, ...rest } = await api.snapshot();
  const bare = devices.map((d) => (d.device === IDS.k235 ? { ...d, battery: [] } : d));
  await start({ ...api, snapshot: async () => ({ ...rest, devices: bare }) });
  go("K235");
  expect(screen.getByText(uk["device.noBattery"])).toBeTruthy();
  expect(screen.queryByRole("tab")).toBeNull();
  expect(screen.queryByRole("button", { name: uk["action.apply"] })).toBeNull();
});

test("Huntsman Mini: ефект пише лише \"Застосувати\" і лише після згоди", async () => {
  const api = demo({ sim: scenarios(FIVE) });
  const apply = vi.spyOn(api, "apply");
  await start(api);
  go("Huntsman Mini");
  expect(screen.getByText(uk["chroma.ansi"])).toBeTruthy();
  // Заміни клавіш у пам'яті цієї клавіатури немає.
  expect(screen.getAllByRole("tab").map((x) => x.textContent)).toEqual([uk["tab.light"], uk["tab.paint"], uk["tab.options"], uk["tab.about"]]);
  fireEvent.click(screen.getByRole("button", { name: uk["chroma.starlight"] }));
  fireEvent.click(screen.getByRole("button", { name: uk["chroma.two"] }));
  expect(apply).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: uk["action.apply"] }));
  const ask = await screen.findByRole("alertdialog");
  expect(ask.textContent).toContain("ніхто не перевіряв");
  fireEvent.click(within(ask).getByRole("button", { name: uk["consent.write"] }));
  await screen.findByText(uk["write.applied.keyboard"]);
  const effect = { mode: "starlight", colors: [[0, 255, 0], [0, 0, 255]], speed: 1, direction: 0 };
  expect(apply).toHaveBeenLastCalledWith(IDS.huntsman, { type: "chromaEffect", effect, again: false }, true, "cable");
  expect(screen.getByText(uk["chroma.stored"])).toBeTruthy();
});

test("Huntsman Mini: повзунок яскравості сам нічого не пише", async () => {
  const api = demo({ sim: scenarios(FIVE) });
  const apply = vi.spyOn(api, "apply");
  await start(api);
  go("Huntsman Mini");
  fireEvent.click(screen.getByRole("tab", { name: uk["tab.options"] }));
  fireEvent.change(screen.getByRole("slider"), { target: { value: "20" } });
  expect(apply).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: new RegExp(`${uk["action.apply"]}: ${uk["light.brightness"]}`) }));
  expect(apply).toHaveBeenCalledWith(IDS.huntsman, { type: "chromaBrightness", level: 51 }, false, "cable");
});

test("у меню найменший заряд без кейса", async () => {
  const snapshot = await demo().snapshot();
  expect(snapshot.devices.map(lowest)).toEqual([64, 75, null]);
});

test("клавіатура: сторінки, вкладки й рядки без миші", async () => {
  await start();
  const press = (init: object) => fireEvent.keyDown(document.activeElement ?? document.body, init);
  press({ key: "4", code: "Digit4", ctrlKey: true });
  expect(document.activeElement?.textContent).toContain(uk["device.keyboard"]);
  expect(screen.getByRole("tab", { name: uk["tab.light"], selected: true })).toBeTruthy();
  press({ key: "Tab", code: "Tab", ctrlKey: true, shiftKey: true });
  expect(document.activeElement).toBe(screen.getByRole("tab", { name: uk["tab.about"], selected: true }));
  // Стрілка лише переводить фокус, вкладку відкриває натискання.
  press({ key: "ArrowLeft" });
  const wheel = screen.getByRole("tab", { name: uk["tab.wheel"] });
  expect([document.activeElement === wheel, wheel.getAttribute("aria-selected")]).toEqual([true, "false"]);
  fireEvent.click(wheel);
  // Поля вимкнених дій пропускаємо.
  press({ key: "ArrowDown", ctrlKey: true });
  expect(document.activeElement).toBe(screen.getByRole("switch", { name: uk["wheel.on"] }));
  fireEvent.click(document.activeElement!);
  await waitFor(() => expect(screen.getByLabelText(uk["wheel.turn"]).matches(":disabled")).toBe(false));
  press({ key: "ArrowDown", ctrlKey: true });
  expect(document.activeElement).toBe(screen.getByLabelText(uk["wheel.turn"]));
  press({ key: "ArrowUp", ctrlKey: true });
  expect(document.activeElement).toBe(screen.getByRole("switch", { name: uk["wheel.on"] }));
});

test("Tab заходить у рисунок клавіатури один раз", async () => {
  await start();
  go(uk["device.keyboard"]);
  tab(uk["tab.keys"]);
  const picture = screen.getByRole("group", { name: uk["keyboard.picture"] });
  expect(within(picture).getAllByRole("button").filter((k) => k.getAttribute("tabindex") === "0")).toHaveLength(1);
});

test("стрілки ходять сіткою за місцем на екрані", () => {
  const box = (left: number, top: number, width = 10) => ({ left, top, right: left + width, bottom: top + 10 });
  // Два ряди по три, під ними широка клавіша.
  const boxes = [box(0, 0), box(12, 0), box(24, 0), box(0, 12), box(12, 12), box(24, 12), box(0, 24, 34)];
  expect([neighbour(boxes, 1, "ArrowDown"), neighbour(boxes, 4, "ArrowUp"), neighbour(boxes, 5, "ArrowDown")]).toEqual([4, 1, 6]);
  expect([neighbour(boxes, 1, "ArrowRight"), neighbour(boxes, 2, "ArrowRight"), neighbour(boxes, 1, "ArrowUp")]).toEqual([2, 3, null]);
});

test("ширина бічної панелі зберігається й не виходить за межі", async () => {
  const api = await start();
  const edge = screen.getByRole("separator", { name: uk["nav.width"] });
  fireEvent.keyDown(edge, { key: "ArrowRight" });
  await waitFor(async () => expect((await api.snapshot()).settings.sideWidth).toBe(190));
  fireEvent.keyDown(edge, { key: "End" });
  await waitFor(() => expect(edge.getAttribute("aria-valuenow")).toBe("280"));
  fireEvent.keyDown(edge, { key: "ArrowRight" });
  expect(edge.getAttribute("aria-valuenow")).toBe("280");
  fireEvent.doubleClick(edge);
  await waitFor(async () => expect((await api.snapshot()).settings.sideWidth).toBe(180));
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
  tab(uk["settings.tab.themes"]);
  // Одна тема - та, що зараз на екрані, далі будь-яка.
  fireEvent.click(screen.getByText(uk["theme.one"]));
  await screen.findByRole("group", { name: uk["theme.all"] });
  fireEvent.click(screen.getByRole("button", { name: uk["theme.ice"] }));
  await waitFor(() => expect(theme()).toBe("light"));
  expect(document.documentElement.style.getPropertyValue("--bg")).toBe(ice.colors.bg);
});

test("для «як у системі» світла й темна теми вибираються окремо", async () => {
  await start();
  const bg = () => document.documentElement.style.getPropertyValue("--bg");
  go(uk["nav.settings"]);
  tab(uk["settings.tab.themes"]);
  const group = (key: "theme.forLight" | "theme.forDark") => within(screen.getByRole("group", { name: uk[key] }));
  expect(group("theme.forLight").getAllByRole("button").length).toBeGreaterThanOrEqual(3);
  expect(group("theme.forDark").getAllByRole("button").length).toBeGreaterThanOrEqual(3);
  fireEvent.click(group("theme.forDark").getByText(uk["theme.night"]));
  fireEvent.click(group("theme.forLight").getByText(uk["theme.lilac"]));
  await waitFor(() => expect(bg()).toBe(lilac.colors.bg));
  systemDark = true;
  listeners.forEach((call) => call());
  await waitFor(() => expect(bg()).toBe(night.colors.bg));
});

test("власна тема: перегляд наживо, попередження, збереження, перейменування й видалення", async () => {
  const api = await start();
  const color = (name: string) => document.documentElement.style.getPropertyValue(`--${name}`);
  const saved = async () => (await api.snapshot()).settings;
  go(uk["nav.settings"]);
  tab(uk["settings.tab.themes"]);
  fireEvent.click(screen.getAllByText(uk["theme.edit"])[0]!);
  // Вбудовану змінити не можна, лише зробити з неї нову.
  expect(screen.queryByText(uk["theme.save"])).toBeNull();
  expect(screen.queryByRole("status")).toBeNull();
  fireEvent.change(screen.getByLabelText(uk["color.muted"]), { target: { value: "#c0c8c0" } });
  expect(color("muted")).toBe("#c0c8c0");
  expect(screen.getByRole("status").textContent).toContain(uk["color.muted"]);
  expect((await saved()).themes).toEqual([]);
  // Скасування повертає збережені кольори.
  fireEvent.click(screen.getByText(uk["action.cancel"]));
  expect(color("muted")).toBe(moss.colors.muted);

  fireEvent.click(screen.getAllByText(uk["theme.edit"])[0]!);
  fireEvent.change(screen.getByLabelText(uk["color.accent"]), { target: { value: "#224488" } });
  fireEvent.change(screen.getByLabelText(uk["theme.name"]), { target: { value: "Море" } });
  fireEvent.click(screen.getByText(uk["theme.saveNew"]));
  expect(await screen.findByRole("button", { name: "Море" })).toBeTruthy();
  expect(await saved()).toMatchObject({ lightTheme: "own-1", themes: [{ id: "own-1", name: "Море", dark: false }] });
  expect(color("accent")).toBe("#224488");

  fireEvent.click(screen.getByText(uk["theme.editOwn"]));
  fireEvent.change(screen.getByLabelText(uk["theme.name"]), { target: { value: "Океан" } });
  fireEvent.click(screen.getByText(uk["theme.save"]));
  expect(await screen.findByRole("button", { name: "Океан" })).toBeTruthy();
  expect((await saved()).themes).toHaveLength(1);

  fireEvent.click(screen.getByText(uk["theme.remove"]));
  expect((await saved()).themes).toHaveLength(1);
  fireEvent.click(screen.getByText("Видалити «Океан» назавжди"));
  await waitFor(() => expect(color("accent")).toBe(moss.colors.accent));
  expect((await saved()).themes).toEqual([]);
});

test("від'єднаний пристрій пояснює, що робити, а повернений показує дані", async () => {
  const api = await start(demo({ sim: scenarios({ mouse: "absent" }) }));
  go(uk["device.mouse"]);
  expect(await screen.findByText(uk["error.notFound"])).toBeTruthy();
  expect(screen.queryByText("0%")).toBeNull();
  await api.setScenario(IDS.mouse, "ready");
  expect(await screen.findByText(uk["link.ready"])).toBeTruthy();
  expect(screen.queryByText(uk["error.notFound"])).toBeNull();
});

test("сонний пристрій лишає останні дані й час", async () => {
  await start(demo({ sim: scenarios({ mouse: "asleep" }) }));
  go(uk["device.mouse"]);
  expect(screen.getByText(uk["link.asleep"])).toBeTruthy();
  expect(screen.getByText(/Останні відомі дані, \d\d:\d\d/)).toBeTruthy();
});

test("попередження про конфліктну програму лише на її пристрої", async () => {
  await start(demo({ conflicts: [{ family: "razer", name: "Razer Synapse" }] }));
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

test("оновлення: GitHub питаємо лише за кнопкою, відкриваємо лише сторінку", async () => {
  const api = demo();
  const check = vi.spyOn(api, "checkUpdate").mockResolvedValue({ state: "newer", version: "9.8.7", install: false });
  const open = vi.spyOn(api, "openRelease");
  await start(api);
  go(uk["nav.settings"]);
  expect(check).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: uk["update.check"] }));
  expect(await screen.findByText(/9\.8\.7/)).toBeTruthy();
  expect([check.mock.calls.length, open.mock.calls.length]).toEqual([1, 0]);
  // Портативну копію інсталятор не замінить.
  expect(screen.queryByRole("button", { name: uk["update.install"] })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: uk["update.open"] }));
  expect(open).toHaveBeenCalledTimes(1);
});

test("оновлення: ставимо лише за кнопкою, видно перебіг, після невдачі можна ще раз", async () => {
  const api = demo();
  vi.spyOn(api, "checkUpdate").mockResolvedValue({ state: "newer", version: "9.8.7", install: true });
  let fail = (_: string) => {};
  const install = vi.spyOn(api, "installUpdate").mockImplementation(() => new Promise((_, reject) => (fail = reject)));
  let tell = (_: UpdateStage) => {};
  await start({ ...api, onUpdate: (call) => ((tell = call), () => {}) });
  go(uk["nav.settings"]);
  fireEvent.click(screen.getByRole("button", { name: uk["update.check"] }));
  const button = await screen.findByRole("button", { name: uk["update.install"] });
  expect(install).not.toHaveBeenCalled();
  fireEvent.click(button);
  expect(install).toHaveBeenCalledWith("9.8.7");
  expect(button.matches(":disabled")).toBe(true);
  act(() => tell({ stage: "loading", percent: 42 }));
  expect(screen.getByText(/42%/)).toBeTruthy();
  act(() => tell({ stage: "waiting" }));
  expect(screen.getByText(uk["update.waiting"])).toBeTruthy();
  act(() => fail("updateSignature"));
  expect((await screen.findByRole("alert")).textContent).toBe(uk["error.updateSignature"]);
  expect(button.matches(":disabled")).toBe(false);
});

test("оновлення: після помилки можна спитати ще раз", async () => {
  await start({ ...demo(), checkUpdate: () => Promise.reject("update") });
  go(uk["nav.settings"]);
  fireEvent.click(screen.getByRole("button", { name: uk["update.check"] }));
  expect((await screen.findByRole("alert")).textContent).toBe(uk["error.update"]);
  expect(screen.getByRole("button", { name: uk["update.check"] }).matches(":disabled")).toBe(false);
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
  await screen.findByRole("heading", { name: en["nav.devices"] });
  waiting[0]!(first);
  await Promise.resolve();
  expect(screen.getByRole("heading", { name: en["nav.devices"] })).toBeTruthy();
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
  expect(apply.mock.calls.map(([device, , confirmed]) => [device, confirmed])).toEqual([
    [IDS.mouse, false],
    [IDS.mouse, true],
  ]);
});

test("скасоване питання нічого не надсилає", async () => {
  const api = await start(demo({ settings: { ...(await demo().snapshot()).settings, consents: allowed("mouse", "mouseButton") } }));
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
  await start(demo({ settings: { ...(await demo().snapshot()).settings, consents: allowed("mouse", "mouseButton") } }));
  go(uk["device.mouse"]);
  expect(screen.getAllByRole("combobox")).toHaveLength(8);
  expect(chosen(uk["mouse.button.forward"])).toBe("Ctrl + Shift + M");
  choose(uk["mouse.button.back"], `${uk["button.keys"]}...`);
  const wait = screen.getByText(uk["keys.press"]);
  fireEvent.keyDown(wait, { code: "ControlLeft", ctrlKey: true });
  fireEvent.keyDown(wait, { code: "KeyK", ctrlKey: true, altKey: true });
  await waitFor(() => expect(chosen(uk["mouse.button.back"])).toBe("Ctrl + Alt + K"));
});

test("схема миші: кнопки DPI зліва зверху, біля лівої кнопки", async () => {
  const { buttons, size } = mouseLayout("1532:009C");
  for (const b of ["topFront", "topBack"] as const) {
    expect(buttons[b].side).toBe("left");
    expect(buttons[b].point[0]).toBeLessThan(buttons.left.point[0]);
    // Перед боковими кнопками, у передній третині корпусу.
    expect(buttons[b].point[1]).toBeLessThan(size[1] / 3);
  }
  // Підписи одного боку не накривають один одного.
  await start();
  go(uk["device.mouse"]);
  const tops = (["left", "topFront", "topBack", "forward", "back"] as const).map((b) => buttons[b].top);
  tops.slice(1).forEach((top, i) => expect(top - tops[i]!).toBeGreaterThanOrEqual(48));
  expect(screen.getByRole("combobox", { name: uk["mouse.button.topFront"] })).toBeTruthy();
});

test("рівні DPI: X та Y окремо, поза межами записати не можна", async () => {
  await start(demo({ settings: { ...(await demo().snapshot()).settings, consents: allowed("mouse", "mouseStages") } }));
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
  const settings = { ...(await demo().snapshot()).settings, consents: allowed("buds", "budsNoise", "budsGesture") };
  const api = await start(demo({ settings }));
  go(uk["device.buds"]);
  choose(uk["gesture.left.triple"], uk["tap.assistant"]);
  await waitFor(() => expect(chosen(uk["gesture.left.triple"])).toBe(uk["tap.assistant"]));
  await api.setScenario(IDS.buds, "refusing");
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
  await start(demo({ sim: scenarios({ buds: "absent" }) }));
  fireEvent.click(screen.getByRole("button", { name: uk["buds.connect"] }));
  fireEvent.click(await screen.findByRole("button", { name: uk["buds.disconnect"] }));
  go(uk["device.buds"]);
  expect(await screen.findByRole("button", { name: uk["buds.connect"] })).toBeTruthy();
});

test("сонну мишу видно, але змінити не можна", async () => {
  await start(demo({ sim: scenarios({ mouse: "asleep" }) }));
  go(uk["device.mouse"]);
  expect(screen.getByRole("button", { name: "500 Гц" }).matches(":disabled")).toBe(true);
  expect(screen.queryByText(uk["mouse.restore"])).toBeNull();
});

test("коліщатко: вимкнене, доки не ввімкнути, а кожна дія змінюється окремо", async () => {
  const api = await start(demo({ autohotkey: true, wheelState: "paused", sim: scenarios({ keyboard: "absent" }) }));
  go(uk["device.keyboard"]);
  // Клавіатури немає, а налаштувати дії однаково можна.
  tab(uk["tab.wheel"]);
  expect(screen.getByText(uk["wheel.autohotkey"])).toBeTruthy();
  expect(screen.queryByText(uk["wheel.state.paused"])).toBeNull();
  const press = screen.getByLabelText(uk["wheel.press"]);
  expect(press.matches(":disabled")).toBe(true);
  expect(screen.getByRole("switch", { name: uk["wheel.pause"] }).matches(":disabled")).toBe(true);
  fireEvent.click(screen.getByRole("switch", { name: uk["wheel.on"] }));
  expect(await screen.findByText(uk["wheel.state.paused"])).toBeTruthy();
  expect(press.matches(":disabled")).toBe(false);
  fireEvent.change(press, { target: { value: "mute" } });
  await waitFor(() => expect((press as HTMLSelectElement).value).toBe("mute"));
  fireEvent.change(screen.getByLabelText(uk["wheel.altTurn"]), { target: { value: "scrollVertical" } });
  await waitFor(async () =>
    expect((await api.snapshot()).settings.wheel).toEqual({
      on: true,
      turn: "volume",
      press: "mute",
      altTurn: "scrollVertical",
      ctrlTurn: "arrows",
      shiftTurn: "scroll",
      ctrlAltTurn: "desktops",
      pauseFullscreen: true,
    }),
  );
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

async function keyboard(...writes: WriteKind[]) {
  const settings = { ...(await demo().snapshot()).settings, consents: allowed("keyboard", ...writes) };
  const api = await start(demo({ settings }));
  const apply = vi.spyOn(api, "apply");
  go(uk["device.keyboard"]);
  return apply;
}

test("підсвітка: зміни лишаються переглядом, доки не натиснуто «Застосувати»", async () => {
  const apply = await keyboard("keyboardLight");
  fireEvent.click(screen.getByText(uk["effect.7"]));
  for (const value of ["4", "3", "2"]) fireEvent.change(screen.getByLabelText(uk["light.brightness"]), { target: { value } });
  // Перехід між вкладками чернетку не губить і нічого не пише.
  tab(uk["tab.keys"]);
  tab(uk["tab.light"]);
  expect(apply).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText(uk["action.apply"]));
  expect(await screen.findByText(uk["keyboard.stored"])).toBeTruthy();
  expect(apply).toHaveBeenCalledTimes(1);
  expect(apply.mock.calls[0]![1]).toMatchObject({ type: "lighting", again: false, lighting: { mode: 7, brightness: 2 } });
  // Без змін звичайного запису немає, лише явний повтор.
  expect(screen.queryByText(uk["action.apply"])).toBeNull();
  fireEvent.click(screen.getByText(uk["keyboard.again"]));
  await waitFor(() => expect(apply).toHaveBeenCalledTimes(2));
  expect(apply.mock.calls[1]![1]).toMatchObject({ again: true });
});

test("шар Fn: прочитане лишається, зайняті комбінації та недоторкана Fn", async () => {
  const apply = await keyboard();
  tab(uk["tab.keys"]);
  expect(screen.queryByRole("button", { name: "Вибрати Fn" })).toBeNull();
  const taken = KEYS.find((k) => FN_TAKEN.has(k.code))!;
  fireEvent.pointerDown(screen.getAllByRole("button", { name: `Вибрати ${taken.name}` })[0]!);
  expect(screen.getByText(new RegExp("вже використовує сама"))).toBeTruthy();
  // У клавіатурі шар порожній, тож без змін писати нічого.
  expect(screen.queryByText(uk["action.apply"])).toBeNull();
  expect(screen.queryByText(uk["keyboard.again"])).toBeNull();
  fireEvent.click(screen.getByText(uk["bind.media"]));
  fireEvent.click(screen.getByText(uk["action.apply"]));
  expect((await screen.findByRole("alertdialog")).textContent).toContain("нинішні призначення прочитано й збережено");
  expect(apply).toHaveBeenCalledTimes(1);
});

/** Клавіатура, яка вже щось має. */
async function stored(patch: Partial<KeyboardDetails>) {
  const api = demo();
  const first = await api.snapshot();
  const put = (more: Partial<KeyboardDetails>): Snapshot => ({
    ...first,
    devices: first.devices.map((d) => (d.details?.type === "keyboard" ? { ...d, details: { ...d.details, ...patch, ...more } } : d)),
  });
  let now = put({});
  let changed = () => {};
  await start({
    ...api,
    snapshot: async () => now,
    onChange: (call) => {
      changed = call;
      return () => {};
    },
  });
  go(uk["device.keyboard"]);
  return (more: Partial<KeyboardDetails>) =>
    act(async () => {
      now = put(more);
      changed();
    });
}

test("клавіатура: видно чужі дії, інший режим, а непрочитане записати не можна", async () => {
  await stored({ elsewhere: true, base: null, fnLayer: [{ key: 4, action: { type: "other", raw: [6, 1, 2, 3] } }] });
  expect(screen.getByText(uk["keyboard.elsewhere"])).toBeTruthy();
  tab(uk["tab.keys"]);
  expect(screen.getByText(/Fn \+ A: Інша дія, код 06 01 02 03/)).toBeTruthy();
  fireEvent.click(screen.getByText(uk["bind.base"]));
  expect(screen.getByText(uk["bind.unknown"])).toBeTruthy();
  expect(screen.getByText<HTMLButtonElement>(uk["action.apply"]).disabled).toBe(true);
});

test("клавіатура: чернетка зникає, коли в клавіатурі виявилося інше", async () => {
  const change = await stored({});
  fireEvent.click(screen.getByText(uk["effect.7"]));
  tab(uk["tab.keys"]);
  fireEvent.click(screen.getByText(uk["bind.media"]));
  expect(screen.getByText(uk["action.apply"])).toBeTruthy();
  await change({ fnLayer: [{ key: 4, action: { type: "disabled" } }] });
  expect(screen.queryByText(uk["action.apply"])).toBeNull();
  expect(screen.getByText(/Fn \+ A/)).toBeTruthy();
  // Підсвітки це не стосувалося.
  tab(uk["tab.light"]);
  expect(screen.getByText(uk["action.apply"])).toBeTruthy();
});

test("клавіатура: через донгл записувати можна за окремою згодою, через Bluetooth ні", async () => {
  const settings = { ...(await demo().snapshot()).settings, consents: allowed("keyboard", "keyboardLight") };
  const api = await start(demo({ settings, sim: scenarios({ mouse: "bluetooth", keyboard: "low" }) }));
  go(uk["device.keyboard"]);
  expect(screen.getAllByText(uk["write.unverified"]).length).toBeGreaterThan(0);
  expect(screen.getByText<HTMLButtonElement>(uk["action.apply"]).disabled).toBe(false);
  // Питання було про донгл: після переходу на кабель стара відповідь нічого не пише.
  const apply = vi.spyOn(api, "apply");
  fireEvent.click(screen.getByText(uk["effect.7"]));
  fireEvent.click(screen.getByText(uk["action.apply"]));
  expect((await screen.findByRole("alertdialog")).textContent).toContain(uk["consent.dongle"]);
  await act(() => api.setScenario(IDS.keyboard, "ready"));
  fireEvent.click(screen.getByText(uk["consent.write"]));
  expect(await screen.findByText(uk["error.moved"])).toBeTruthy();
  expect(apply.mock.lastCall!.slice(2)).toEqual([true, "dongle"]);
  await act(() => api.setScenario(IDS.keyboard, "bluetooth"));
  await waitFor(() => expect(screen.getByText<HTMLButtonElement>(uk["action.apply"]).disabled).toBe(true));
  expect(screen.getByText(uk["error.overBluetooth"])).toBeTruthy();
  go(uk["device.mouse"]);
  expect(screen.getByText(uk["error.overBluetooth"])).toBeTruthy();
  expect(screen.queryByText(uk["mouse.button.left"])).toBeNull();
});

test("кольори клавіш: пензель, гумка й лише один запис", async () => {
  const apply = await keyboard("keyboardPaint");
  tab(uk["tab.paint"]);
  fireEvent.pointerDown(screen.getByRole("button", { name: "Пофарбувати A" }));
  fireEvent.pointerDown(screen.getByRole("button", { name: "Пофарбувати B" }));
  fireEvent.click(screen.getByText(uk["paint.erase"]));
  fireEvent.pointerDown(screen.getByRole("button", { name: "Пофарбувати B" }));
  fireEvent.click(screen.getByText(uk["action.apply"]));
  await screen.findByText(uk["keyboard.stored"]);
  expect(apply.mock.calls.map((c) => c[1])).toEqual([
    { type: "paint", paint: { colors: [{ key: 4, color: [255, 0, 0] }], brightness: 5 }, again: false },
  ]);
});

test("макроси: запис натискань, повтори, один запис і призначення на клавішу", async () => {
  const apply = await keyboard("keyboardMacros", "keyboardFn");
  tab(uk["tab.macros"]);
  fireEvent.click(screen.getByText(uk["macro.new"]));
  fireEvent.click(screen.getByText(uk["macro.start"]));
  // Tab і Ctrl + 1 теж ідуть у макрос, а не керують вікном.
  for (const [type, code] of [["keyDown", "ControlLeft"], ["keyDown", "Digit1"], ["keyUp", "Digit1"], ["keyUp", "ControlLeft"], ["keyDown", "Tab"]] as const)
    fireEvent[type](document.body, { code, ctrlKey: true });
  fireEvent.click(screen.getByText(uk["macro.stop"]));
  fireEvent.change(screen.getByLabelText(uk["macro.repeat"]), { target: { value: "0" } });
  expect(screen.getByText(uk["action.apply"]).matches(":disabled")).toBe(true);
  fireEvent.change(screen.getByLabelText(uk["macro.repeat"]), { target: { value: "2" } });
  expect(apply).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText(uk["action.apply"]));
  await screen.findByText(uk["keyboard.stored"]);
  expect(apply).toHaveBeenCalledTimes(1);
  const change = apply.mock.calls[0]![1];
  if (change.type !== "macros") throw new Error(change.type);
  expect(change.macros[0]!.repeat).toBe(2);
  // Клавішу, яку не встигли відпустити, макрос відпускає сам.
  expect(change.macros[0]!.steps.filter((s) => s.type !== "pause")).toEqual([
    { type: "down", key: 0xe0 },
    { type: "down", key: 0x1e },
    { type: "up", key: 0x1e },
    { type: "up", key: 0xe0 },
    { type: "down", key: 0x2b },
    { type: "up", key: 0x2b },
  ]);
  tab(uk["tab.keys"]);
  fireEvent.pointerDown(screen.getByRole("button", { name: "Вибрати A" }));
  const choice = screen.getByRole("option", { name: "Макрос: Макрос 1" }) as HTMLOptionElement;
  fireEvent.change(choice.closest("select")!, { target: { value: choice.value } });
  fireEvent.click(screen.getByText(uk["action.apply"]));
  await waitFor(() => expect(apply).toHaveBeenCalledTimes(2));
  expect(apply.mock.calls[1]![1]).toMatchObject({ binds: [{ key: 4, action: { type: "macro", index: 0 } }] });
  // Макрос на клавіші прибрати не можна.
  tab(uk["tab.macros"]);
  await waitFor(() => expect(screen.getByText("Fn + A")).toBeTruthy());
  expect(screen.getByText(uk["macro.remove"]).matches(":disabled")).toBe(true);
});

test("макроси: чужі видно, а непрочитані замінити не можна", async () => {
  await stored({ macros: [{ name: "", steps: [{ type: "down", key: 4 }, { type: "other", raw: [1, 2, 3, 4] }], repeat: 1 }] });
  tab(uk["tab.macros"]);
  expect(screen.getByText(uk["macro.foreign"])).toBeTruthy();
  expect(screen.getByLabelText(uk["macro.repeat"]).matches(":disabled")).toBe(true);
  cleanup();
  await stored({ macros: null });
  tab(uk["tab.macros"]);
  expect(screen.getByText(uk["macro.unknown"])).toBeTruthy();
  expect(screen.getByText(uk["macro.new"]).matches(":disabled")).toBe(true);
});

test("параметри: одна зміна, один запис", async () => {
  const apply = await keyboard("keyboardOptions");
  tab(uk["tab.options"]);
  fireEvent.click(screen.getByRole("switch", { name: uk["options.windows"] }));
  fireEvent.change(screen.getByLabelText(uk["options.sleep"]), { target: { value: "2" } });
  expect(apply).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText(uk["action.apply"]));
  await screen.findByText(uk["keyboard.stored"]);
  expect(apply.mock.calls.map((c) => c[1])).toEqual([{ type: "keyboardOptions", lockWindows: true, lockAltF4: false, sleep: 2, response: 1 }]);
});

test("параметри: ще не записане треба вибрати самому", async () => {
  await stored({ options: { lockWindows: null, lockAltF4: false, sleep: 255, response: 255 } });
  tab(uk["tab.options"]);
  expect(chosen(uk["options.windows"])).toBe(uk["options.one"]);
  choose(uk["options.windows"], uk["options.both"]);
  expect(screen.getByRole("switch", { name: uk["options.windows"] }).getAttribute("aria-checked")).toBe("true");
  expect(screen.getByText(uk["action.apply"]).matches(":disabled")).toBe(true);
});

test("скидання питає щоразу й каже, що зникне", async () => {
  const apply = await keyboard("keyboardReset");
  tab(uk["tab.options"]);
  fireEvent.click(screen.getByText(uk["reset.do"]));
  expect(screen.getByRole("alertdialog").textContent).toContain("Зникнуть призначення обох шарів, усі макроси");
  expect(document.activeElement?.textContent).toBe(uk["action.cancel"]);
  expect(apply).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText(uk["consent.reset.yes"]));
  await waitFor(() => expect(apply).toHaveBeenCalledTimes(1));
  expect(apply.mock.calls[0]!.slice(1, 3)).toEqual([{ type: "resetKeyboard" }, true]);
});

test("файл клавіатури відкривається як перегляд і нічого не пише", async () => {
  const apply = await keyboard("keyboardMacros");
  tab(uk["tab.options"]);
  const file = JSON.stringify({ format: "device-hub-keyboard", version: 1, macros: [{ name: "Привіт", steps: [{ type: "down", key: 4 }, { type: "up", key: 4 }], repeat: 1 }], fnLayer: [{ key: 4, action: { type: "macro", index: 0 } }] });
  const input = document.querySelector("input[type=file]")!;
  fireEvent.change(input, { target: { files: [{ text: async () => file }] } });
  expect(await screen.findByText(/Макроси, Клавіші \(З Fn\)/)).toBeTruthy();
  expect(apply).not.toHaveBeenCalled();
  tab(uk["tab.macros"]);
  expect((screen.getByLabelText(uk["macro.name"]) as HTMLInputElement).value).toBe("Привіт");
  tab(uk["tab.options"]);
  fireEvent.change(input.isConnected ? input : document.querySelector("input[type=file]")!, { target: { files: [{ text: async () => "{}" }] } });
  expect(await screen.findByText(uk["backup.bad"])).toBeTruthy();
});

test("файл клавіатури: туди й назад, а чуже й зіпсоване не береться", async () => {
  const d = (await demo().snapshot()).devices.find((x) => x.kind === "keyboard")!.details as KeyboardDetails;
  const other = { key: 5, action: { type: "other" as const, raw: [6, 0, 3, 1] as [number, number, number, number] } };
  const own: KeyboardDetails = { ...d, fnLayer: [other], macros: [{ name: "", steps: [{ type: "down", key: 9 }], repeat: 1 }], paint: { colors: [{ key: 4, color: [1, 2, 3] }], brightness: 4 } };
  const file = imported(exported(own))!;
  expect(file).toMatchObject({ fnLayer: own.fnLayer, macros: own.macros, paint: own.paint, options: own.options });
  // На тій самій клавіатурі незрозуміле лишається на місці, а на іншій його не вигадуємо.
  expect(fitting(file, own)).toEqual({ backup: file, skipped: 0 });
  const there = fitting(file, { ...d, fnLayer: [], macros: [] });
  expect([there.skipped, there.backup.fnLayer, there.backup.macros![0]!.steps]).toEqual([2, [], []]);
  // Параметри, яких ще не записували, файл не псують.
  const blank = { ...own, options: { ...own.options!, sleep: 255, response: 255 } };
  expect(imported(exported(blank))).toMatchObject({ options: null, base: own.base });
  expect([lost(blank), lost({ ...own, options: { ...own.options!, response: 9 } }), lost({ ...own, fnLayer: [] })]).toEqual([2, 3, 1]);
  for (const bad of ["", "[]", '{"format":"x"}', JSON.stringify({ ...JSON.parse(exported(own)), options: { ...own.options, sleep: 9 } }), JSON.stringify({ ...JSON.parse(exported(own)), base: [other, other] })])
    expect(imported(bad)).toBeNull();
});

test("файл клавіатури: ефект застосовують після кольорів, навіть якщо він той самий", async () => {
  const d = (await demo().snapshot()).devices.find((x) => x.kind === "keyboard")!.details as KeyboardDetails;
  const paint = { colors: [{ key: 4, color: [1, 2, 3] as [number, number, number] }], brightness: 4 };
  const effect = { mode: 1, color: [9, 9, 9] as [number, number, number], colorful: false, brightness: 5, speed: 3, direction: 0 };
  const lit: KeyboardDetails = { ...d, glow: "effect", effect, paint };
  expect(pending(imported(exported(lit))!, lit)).toEqual([]);
  expect(pending(imported(exported(lit))!, { ...lit, paint: null })).toEqual(["paint", "lighting"]);
  // Скидання вмикає веселку, а кольорів не стирає: увімкнути їх усе одно треба.
  const painted: KeyboardDetails = { ...lit, glow: "paint" };
  expect(pending(imported(exported(painted))!, lit)).toEqual(["paint"]);
});

test("власні кольори не губить чернетку ефекту", async () => {
  await keyboard("keyboardLight", "keyboardPaint");
  fireEvent.click(screen.getByText(uk["effect.7"]));
  tab(uk["tab.paint"]);
  fireEvent.click(screen.getByText(uk["action.apply"]));
  await screen.findByText(uk["keyboard.stored"]);
  tab(uk["tab.light"]);
  expect(screen.getByText(uk["effect.7"]).getAttribute("aria-pressed")).toBe("true");
});

test("миша: макрос і запуск програми стають на кнопку через вільну F-клавішу", async () => {
  const api = await start();
  const settings = vi.spyOn(api, "changeSettings");
  const apply = vi.spyOn(api, "apply");
  go(uk["device.mouse"]);
  const button = uk["mouse.button.back"];
  // Нічого не пропонуємо, доки власник сам не вибрав дію на кнопці.
  expect(screen.queryByText(uk["helper.title"])).toBeNull();
  choose(button, `${uk["helper.new.launch"]}...`);
  expect(screen.getByText(`Для кнопки: ${button}`)).toBeTruthy();
  const save = () => screen.getByText(uk["consent.write"]) as HTMLButtonElement;
  expect(save().disabled).toBe(true);
  fireEvent.change(screen.getByLabelText(uk["helper.path"]), { target: { value: "notepad.exe" } });
  expect(save().disabled).toBe(true);
  fireEvent.click(screen.getByText(uk["helper.browse"]));
  await waitFor(() => expect(save().disabled).toBe(false));
  fireEvent.click(save());
  const helper = { key: 0x73, action: { type: "launch", path: "C:\\Example\\app.exe", args: "" } };
  expect(settings.mock.calls.at(-1)![0]).toMatchObject({ helpers: { list: [helper] } });
  await waitFor(() => expect(apply.mock.calls.at(-1)?.[1]).toEqual({ type: "button", button: "back", action: { type: "key", modifiers: 0, usage: 0x73 } }));
  // Дію вже можна вибрати й для іншої кнопки.
  await waitFor(() => expect(screen.getAllByText("Запуск: app.exe").length).toBeGreaterThan(0));
});

test("вільна клавіша для дії миші: зайнятих не беремо, макрос не запускає сам себе", () => {
  const list = [{ key: 0x73, action: { type: "launch" as const, path: "C:\\a.exe", args: "" } }];
  const hotkeys = { connect: { modifiers: 0, usage: 0x72 }, noise: null };
  const buttons = [{ button: "back" as const, action: { type: "key" as const, modifiers: 1, usage: 0x71 }, raw: [] }];
  expect(freeKey({ helpers: { pauseFullscreen: true, list }, hotkeys }, buttons)).toBe(0x70);
  const made = (key: number) => ({ key: 0x70, action: { type: "macro" as const, macro: { name: "", repeat: 1, steps: [{ type: "down" as const, key }, { type: "up" as const, key }] } } });
  expect([made(4), made(0x68)].map(goodHelper)).toEqual([true, false]);
});

test("жива підсвітка: спершу перевірка, потім усе застосовується одразу", async () => {
  const api = await start();
  const apply = vi.spyOn(api, "apply");
  const settings = vi.spyOn(api, "changeSettings");
  go(uk["device.keyboard"]);
  tab(uk["tab.live"]);
  expect(screen.getByRole("button", { name: uk["live.mode.music"] }).matches(":disabled")).toBe(true);
  fireEvent.click(screen.getByText(uk["live.try"]));
  expect((await screen.findByRole("alertdialog")).textContent).toContain("У пам'ять нічого не пишеться");
  fireEvent.click(screen.getByText(uk["consent.write"]));
  await waitFor(() => expect(screen.queryByText(uk["live.try"])).toBeNull());
  expect(apply.mock.calls.at(-1)!.slice(1, 3)).toEqual([{ type: "liveTry" }, true]);
  fireEvent.click(screen.getByRole("button", { name: uk["live.mode.music"] }));
  expect(settings.mock.calls.at(-1)![0]).toMatchObject({ live: { mode: "music" } });
  await waitFor(() => expect(screen.getByLabelText(uk["live.sensitivity"])).toBeTruthy());
  choose(uk["live.scheme"], uk["live.scheme.pulse"]);
  expect(settings.mock.calls.at(-1)![0]).toMatchObject({ live: { mode: "music", scheme: "pulse" } });
  fireEvent.click(screen.getByRole("switch", { name: uk["live.darkLocked"] }));
  expect(settings.mock.calls.at(-1)![0]).toMatchObject({ live: { darkLocked: true } });
});

test("екран: час ставить кнопка, а без файлу записувати нічого", async () => {
  const apply = await keyboard("keyboardClock", "keyboardScreen");
  tab(uk["tab.screen"]);
  expect(screen.getByText(uk["action.apply"]).matches(":disabled")).toBe(true);
  expect(apply).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText(uk["clock.set"]));
  await waitFor(() => expect(apply.mock.calls.map((c) => c[1])).toEqual([{ type: "keyboardClock" }]));
});

test("бокова підсвітка: окремі команди ввімкнути й вимкнути, лише після згоди", async () => {
  const apply = await keyboard();
  expect(screen.getByText(uk["light.side.hint"])).toBeTruthy();
  const off = () => screen.getByRole("button", { name: uk["light.side.off"] });
  fireEvent.click(off());
  const ask = await screen.findByRole("alertdialog");
  expect(ask.textContent).toContain("стирає збережений ефект");
  fireEvent.click(within(ask).getByRole("button", { name: uk["consent.write"] }));
  await screen.findByText(uk["light.side.wasOff"]);
  // Чи світить вона насправді, програма не знає, тож те саме можна надіслати ще раз.
  expect(off().matches(":disabled")).toBe(false);
  expect(apply).toHaveBeenLastCalledWith(IDS.keyboard, { type: "sideLight", on: false }, true, "cable");
});

test("живий вигляд читає кольори лише доти, доки на нього дивляться", async () => {
  const api = demo();
  const colors = vi.spyOn(api, "colors").mockResolvedValue([{ key: 0x04, color: [1, 2, 3] }]);
  const apply = vi.spyOn(api, "apply");
  await start(api);
  go(uk["device.keyboard"]);
  expect(colors).not.toHaveBeenCalled();
  const now = () => screen.getByRole("button", { name: uk["light.now"] });
  fireEvent.click(now());
  await waitFor(() => expect(document.querySelector<SVGElement>('.smooth rect[style*="1, 2, 3"]')).toBeTruthy());
  await waitFor(() => expect(colors.mock.calls.length).toBeGreaterThan(1));
  // Вибраний ефект - чернетка: її видно в перегляді, і читання зупиняється.
  fireEvent.click(screen.getByRole("button", { name: uk[EFFECTS[3]!.name] }));
  expect(now().getAttribute("aria-pressed")).toBe("false");
  const count = colors.mock.calls.length;
  await new Promise((done) => setTimeout(done, 300));
  expect(colors).toHaveBeenCalledTimes(count);
  expect(apply).not.toHaveBeenCalled();
});

test("живий вигляд: невдалу причину видно, а старих кольорів уже ні", async () => {
  const api = demo();
  vi.spyOn(api, "colors").mockRejectedValue("unfinished");
  await start(api);
  go(uk["device.keyboard"]);
  fireEvent.click(screen.getByRole("button", { name: uk["light.now"] }));
  expect((await screen.findByRole("alert")).textContent).toBe(uk["error.unfinished"]);
});

test("бібліотека: зіпсований файл не губить решти", async () => {
  const api = demo();
  const entry = { name: "cat.gif", kind: "image/gif", crop: { zoom: 1, x: 0.5, y: 0.5 }, thumb: "data:image/png;base64,AAAA" };
  await api.library.add(entry, new ArrayBuffer(3));
  const apply = vi.spyOn(api, "apply");
  await start(api);
  go(uk["device.keyboard"]);
  tab(uk["tab.screen"]);
  const saved = await screen.findByRole("button", { name: "cat.gif" });
  expect(screen.getByText(uk["library.add"]).matches(":disabled")).toBe(true);
  fireEvent.click(saved);
  await screen.findByText(uk["screen.bad"]);
  expect(screen.getByRole("button", { name: "cat.gif" })).toBeTruthy();
  expect(apply).not.toHaveBeenCalled();
});

test("екран: гіфка вкладається в 140 кадрів і зберігає темп", () => {
  const total = (list: { delay: number }[]) => list.reduce((sum, f) => sum + f.delay, 0);
  expect(fit([40, 100])).toEqual([{ index: 0, delay: 40 }, { index: 1, delay: 100 }]);
  // Довга затримка - кілька однакових кадрів, а закороткі кадри пропускаються.
  expect(fit([1000, 40]).map((f) => [f.index, f.delay])).toEqual([[0, 500], [0, 500], [1, 40]]);
  const quick = fit(Array(100).fill(20));
  expect([quick.length, total(quick)]).toEqual([62, 1984]);
  const long = fit(Array(400).fill(50));
  expect([long.length, long.at(-1)!.index]).toEqual([140, 397]);
  expect(Math.abs(total(long) - 20_000)).toBeLessThan(200);
  for (const list of [fit([5]), fit([3, 3]), fit(Array(500).fill(900))]) {
    expect(list.length).toBeLessThanOrEqual(140);
    expect(list.every((f) => f.delay >= 32 && f.delay <= 510)).toBe(true);
  }
  expect(size(140)).toBe(9_072_256);
});

test("екран: обрізання й кольори", () => {
  expect(place(270, 240, { zoom: 0, x: 0.5, y: 0.5 })).toEqual({ left: 0, top: 60, width: 135, height: 120 });
  expect(place(270, 240, { zoom: 1, x: 1, y: 0.5 })).toEqual({ left: -135, top: 0, width: 270, height: 240 });
  const rgba = new Uint8Array(135 * 240 * 4);
  rgba.set([255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255]);
  const out = new Uint8Array(135 * 240 * 2);
  rgb565(rgba, out, 0);
  expect([...out.subarray(0, 8)]).toEqual([0x00, 0xf8, 0xe0, 0x07, 0x1f, 0x00, 0, 0]);
});

test("кроки макросу: пари, паузи й пам'ять", () => {
  const press = (key: number, down: boolean, at: number) => ({ key, down, at });
  const all = [press(4, false, 0), press(4, true, 100), press(5, true, 104), press(4, false, 153), press(5, false, 1160)];
  const steps = fromPresses(all, true);
  expect(steps).toEqual([
    { type: "down", key: 4 },
    { type: "down", key: 5 },
    { type: "pause", ms: 50 },
    { type: "up", key: 4 },
    { type: "pause", ms: 1010 },
    { type: "up", key: 5 },
  ]);
  expect(fromPresses(all, false).filter((s) => s.type === "pause").map((s) => s.ms)).toEqual([30, 30, 30]);
  expect(remove(steps, 0).filter((s) => s.type !== "pause")).toEqual([{ type: "down", key: 5 }, { type: "up", key: 5 }]);
  expect(isSound(replaceKey(steps, 0, 5))).toBe(false);
  expect(isSound(replaceKey(steps, 0, 6))).toBe(true);
  const short = steps.slice(1, 2).concat(steps.slice(5));
  expect([move(short, 0, 1), move(short, 0, -1)]).toEqual([null, null]);
  expect(bytes([{ name: "", steps, repeat: 3 }, { name: "", steps: [], repeat: 1 }])).toBe(400 + 8 + 72);
});

test("спливна панель: типово лише заряд, вибір, порядок і скидання", async () => {
  const api = await start();
  const popup = async () => (await api.snapshot()).settings.popup;
  const standard = await popup();
  expect(standard.every((d) => d.shown && d.data.join() === "battery" && d.buttons.length === 0)).toBe(true);
  go(uk["nav.settings"]);
  tab(uk["settings.tab.popup"]);
  const buds = () => within(screen.getByRole("region", { name: uk["device.buds"] }));
  fireEvent.click(within(buds().getByRole("group", { name: "Навушники: Дані" })).getByText(uk["popup.data.noise"]));
  await waitFor(async () => expect((await popup())[1]!.data).toEqual(["battery", "noise"]));
  fireEvent.click(within(buds().getByRole("group", { name: "Навушники: Кнопки" })).getByText(uk["popup.buttons.connect"]));
  await waitFor(async () => expect((await popup())[1]!.buttons).toEqual(["connect"]));
  fireEvent.click(buds().getByRole("button", { name: "Вище: Навушники" }));
  await waitFor(async () => expect((await popup()).map((d) => d.device)).toEqual([IDS.buds, IDS.mouse, IDS.keyboard]));
  fireEvent.click(screen.getByRole("switch", { name: "Показувати: Миша" }));
  await waitFor(async () => expect((await popup())[1]!.shown).toBe(false));
  fireEvent.click(screen.getByText(uk["popup.reset"]));
  await waitFor(async () => expect(await popup()).toEqual(standard));
});

test("кадр будь-якого ефекту має колір або темряву для кожної клавіші", () => {
  for (const { mode } of EFFECTS)
    for (const colorful of [true, false])
      for (const t of [0, 0.7, 33.3]) {
        const all = frame({ mode, color: [9, 200, 255], colorful, brightness: 3, speed: 5, direction: 0 }, t);
        expect(all).toHaveLength(KEYS.length);
        for (const c of all) expect(c === null || c.every((v) => Number.isInteger(v) && v >= 0 && v <= 255)).toBe(true);
        if (mode === 0) expect(all.every((c) => c === null)).toBe(true);
      }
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

import { useLayoutEffect, useSyncExternalStore } from "react";
import type { ColorName, Settings, Theme, ThemeColors } from "./api";
import dark from "../../themes/dark.json";
import graphite from "../../themes/graphite.json";
import ice from "../../themes/ice.json";
import light from "../../themes/light.json";
import lilac from "../../themes/lilac.json";
import night from "../../themes/night.json";

/** Вбудовані теми, ті самі файли читає Rust. Назви лежать у перекладах. */
export const BUILT_IN: Theme[] = [light, ice, lilac, dark, night, graphite].map((t) => ({ ...t, name: "" }));
export const COLOR_NAMES = Object.keys(light.colors) as ColorName[];
export const isBuiltIn = (theme: Theme) => BUILT_IN.some((t) => t.id === theme.id);

/** Пари "напис на тлі", які справді є у вікні. */
export const PAIRS: [ColorName, ColorName][] = [
  ["text", "panel"],
  ["text", "bg"],
  ["text", "cap"],
  ["muted", "panel"],
  ["muted", "bg"],
  ["muted", "cap"],
  ["on", "accent"],
  ["ok", "panel"],
  ["warn", "panel"],
];
export const READABLE = 4.5;

/** Контраст за WCAG, від 1 до 21. */
export function contrast(a: string, b: string): number {
  const light = (color: string) => {
    const [red, green, blue] = [1, 3, 5].map((i) => {
      const v = parseInt(color.slice(i, i + 2), 16) / 255;
      return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
    }) as [number, number, number];
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
  };
  const [x, y] = [light(a), light(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

export const allThemes = (s: Settings): Theme[] => [...BUILT_IN, ...s.themes];

/** Тема вікна, як `Settings::window_theme` у Rust. */
export function windowTheme(s: Settings, systemDark: boolean): Theme {
  const find = (id: string) => allThemes(s).find((t) => t.id === id);
  return find(s.theme) ?? find(systemDark ? s.darkTheme : s.lightTheme) ?? BUILT_IN[systemDark ? 3 : 0]!;
}

const system = () => window.matchMedia("(prefers-color-scheme: dark)");
function watch(call: () => void) {
  const query = system();
  query.addEventListener("change", call);
  return () => query.removeEventListener("change", call);
}
export const useSystemDark = () => useSyncExternalStore(watch, () => system().matches);

/** Кольори теми, яку змінюють просто зараз. */
export type Draft = { dark: boolean; colors: ThemeColors };

/**
 * Ставить тему й мову на документ. Тема "як у системі" змінюється разом із Windows, без перезапуску.
 * `draft` тимчасово замінює збережену тему.
 */
export function useDocument(settings: Settings | undefined, draft: Draft | undefined) {
  const systemDark = useSystemDark();
  // До малювання: інакше вікно на мить блимає старою темою.
  useLayoutEffect(() => {
    if (!settings) return;
    const root = document.documentElement;
    const theme = draft ?? windowTheme(settings, systemDark);
    for (const name of COLOR_NAMES) root.style.setProperty(`--${name}`, theme.colors[name]);
    root.dataset.theme = theme.dark ? "dark" : "light";
    root.lang = settings.language;
  }, [settings, draft, systemDark]);
}

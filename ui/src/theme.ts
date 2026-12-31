import { useEffect, useSyncExternalStore } from "react";
import type { Lang, Theme } from "./api";

const dark = () => window.matchMedia("(prefers-color-scheme: dark)");

function watch(call: () => void) {
  const query = dark();
  query.addEventListener("change", call);
  return () => query.removeEventListener("change", call);
}

/** Ставить тему й мову на документ. Тема "як у системі" змінюється разом із Windows, без перезапуску. */
export function useDocument(theme: Theme | undefined, lang: Lang | undefined) {
  const systemDark = useSyncExternalStore(watch, () => dark().matches);
  useEffect(() => {
    if (!theme || !lang) return;
    const system = systemDark ? "dark" : "light";
    document.documentElement.dataset.theme = theme === "system" ? system : theme;
    document.documentElement.lang = lang;
  }, [theme, lang, systemDark]);
}

import { createContext, useContext } from "react";
import en from "../../locales/en.json";
import uk from "../../locales/uk.json";
import type { Lang } from "./api";

export type Key = keyof typeof uk;
type Args = Record<string, string | number>;

const texts: Record<Lang, Record<Key, string>> = { uk, en };

export function translate(lang: Lang, key: Key, args: Args = {}): string {
  return Object.entries(args).reduce((text, [name, value]) => text.replaceAll(`{${name}}`, String(value)), texts[lang][key]);
}

export const LangContext = createContext<Lang>("uk");

export function useText() {
  const lang = useContext(LangContext);
  return {
    t: (key: Key, args?: Args) => translate(lang, key, args),
    number: (value: number) => value.toLocaleString(lang === "uk" ? "uk-UA" : "en-GB"),
    date: (unix: number) => new Date(unix * 1000).toLocaleDateString(lang === "uk" ? "uk-UA" : "en-GB"),
    time: (unix: number) =>
      new Date(unix * 1000).toLocaleTimeString(lang === "uk" ? "uk-UA" : "en-GB", { hour: "2-digit", minute: "2-digit" }),
  };
}

/** Коди помилок приходять із Rust, тому незнайомий код не має ламати сторінку. */
export function errorKey(code: string): Key {
  const key = `error.${code}`;
  return key in uk ? (key as Key) : "error.io";
}

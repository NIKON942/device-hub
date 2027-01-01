import { createContext, type ReactNode, useContext } from "react";
import { type Api, type Change, type Device, type Settings, type WriteKind, consentsOf } from "./api";

interface Changes {
  /** Надсилає зміну пристрою цієї сторінки. Якщо потрібна згода, програма спитає про неї вгорі. */
  send(change: Change): void;
  consents: WriteKind[];
  /** Кольори клавіш цієї миті й бібліотека картинок: до пристрою звідси йде лише читання. */
  api: Pick<Api, "colors" | "library"> | null;
}

export type Send = (device: Device, change: Change) => void;

const ChangesContext = createContext<Changes>({ send: () => {}, consents: [], api: null });
export const useChanges = () => useContext(ChangesContext);

/** Усе всередині змінює саме цей пристрій. */
export function ChangesOf({ device, settings, send, api, children }: { device: Device; settings: Settings; send: Send; api?: Api; children: ReactNode }) {
  return <ChangesContext value={{ send: (change) => send(device, change), consents: consentsOf(settings, device), api: api ?? null }}>{children}</ChangesContext>;
}

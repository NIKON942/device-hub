import { createContext, type ReactNode, useContext } from "react";
import { type Change, type Device, type Settings, type WriteKind, consentsOf } from "./api";

interface Changes {
  /** Надсилає зміну пристрою цієї сторінки. Якщо потрібна згода, програма спитає про неї вгорі. */
  send(change: Change): void;
  consents: WriteKind[];
}

export type Send = (device: Device, change: Change) => void;

const ChangesContext = createContext<Changes>({ send: () => {}, consents: [] });
export const useChanges = () => useContext(ChangesContext);

/** Усе всередині змінює саме цей пристрій. */
export function ChangesOf({ device, settings, send, children }: { device: Device; settings: Settings; send: Send; children: ReactNode }) {
  return <ChangesContext value={{ send: (change) => send(device, change), consents: consentsOf(settings, device) }}>{children}</ChangesContext>;
}

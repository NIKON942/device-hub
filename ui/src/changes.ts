import { createContext, useContext } from "react";
import type { Change, WriteKind } from "./api";

interface Changes {
  /** Надсилає зміну. Якщо потрібна згода, програма спитає про неї вгорі сторінки. */
  send(change: Change): void;
  consents: WriteKind[];
}

export const ChangesContext = createContext<Changes>({ send: () => {}, consents: [] });
export const useChanges = () => useContext(ChangesContext);

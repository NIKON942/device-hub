import list from "../../models/models.json";
import type { DeviceId, Kind, PopupButtons, PopupData } from "./api";
import type { Key } from "./i18n";

export type Family = "razer" | "oppo" | "aula" | "logitech";
/** Опис моделі з `models/models.json`. Той самий файл читає Rust. */
export interface Model {
  device: DeviceId;
  family: Family;
  name: string;
  short: string;
  /** Чи перевіряв хтось програму на справжньому пристрої. */
  tested: boolean;
  battery: boolean;
  data: PopupData[];
  buttons: PopupButtons[];
}
const MODELS = list as unknown as Model[];

/** Другий такий самий пристрій, `...#2`, має той самий опис. */
export const modelOf = (device: DeviceId) => MODELS.find((m) => m.device === device.split("#")[0]);
export const isTested = (device: DeviceId) => modelOf(device)?.tested ?? true;

/** "Клавіатура", а коли їх кілька - коротка назва моделі. Те саме робить `device_name` у Rust. */
export function nameOf(t: (key: Key) => string, device: DeviceId, among: DeviceId[]): string {
  const kind = (id: DeviceId) => id.split("/")[0] as Kind;
  const same = among.filter((d) => kind(d) === kind(device)).length;
  return (same > 1 && modelOf(device)?.short) || t(`device.${kind(device)}`);
}

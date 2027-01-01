import type { Picture } from "./api";

// Межі повторюють crates/hub-core/src/screen.rs.
export const WIDTH = 135;
export const HEIGHT = 240;
export const MAX_FRAMES = 140;
export const MIN_DELAY = 32;
export const MAX_DELAY = 510;
const FRAME = WIDTH * HEIGHT * 2;
/** Більших кадрів у пам'яті не тримаємо: екран малий, а гіфка може мати сотню кадрів. */
const LARGEST = 720;

/** Скільки байтів займе картинка на екрані клавіатури. */
export const size = (frames: number) => 256 + frames * FRAME;

export interface Timed {
  /** Номер кадру в самій гіфці. */
  index: number;
  delay: number;
}

/**
 * Вкладає гіфку в межі екрана, не змінюючи темпу: задовгі затримки ділить на однакові кадри, а
 * зайві кадри пропускає рівномірно. Довша за 71 секунду грає швидше, ніж була.
 */
export function fit(delays: number[]): Timed[] {
  const exact = delays.flatMap((d, index) => {
    const parts = Math.max(1, Math.ceil(d / MAX_DELAY));
    return Array.from({ length: parts }, () => ({ index, delay: Math.round(d / parts) }));
  });
  if (delays.length === 1) return [{ index: 0, delay: MAX_DELAY }];
  if (exact.length <= MAX_FRAMES && exact.every((f) => f.delay >= MIN_DELAY)) return exact;
  const total = delays.reduce((sum, d) => sum + d, 0);
  const count = Math.max(1, Math.min(MAX_FRAMES, Math.floor(total / MIN_DELAY)));
  const step = total / count;
  const delay = Math.min(MAX_DELAY, Math.max(MIN_DELAY, Math.round(step)));
  let index = 0;
  let end = delays[0] ?? 0;
  return Array.from({ length: count }, (_, k) => {
    while (index + 1 < delays.length && end <= k * step) end += delays[++index]!;
    return { index, delay };
  });
}

/** Видима частина: `zoom` 0 - уся картинка з полями, 1 - якраз заповнює екран, далі ближче. */
export interface Crop {
  zoom: number;
  /** Від 0 до 1: який край видно. */
  x: number;
  y: number;
}

/** Куди й якого розміру намалювати картинку `w` на `h`. */
export function place(w: number, h: number, { zoom, x, y }: Crop): { left: number; top: number; width: number; height: number } {
  const whole = Math.min(WIDTH / w, HEIGHT / h);
  const cover = Math.max(WIDTH / w, HEIGHT / h);
  const scale = zoom <= 1 ? whole + (cover - whole) * zoom : cover * zoom;
  const [width, height] = [w * scale, h * scale];
  return { left: (WIDTH - width) * x, top: (HEIGHT - height) * y, width, height };
}

/** RGBA у RGB565, молодший байт першим. */
export function rgb565(rgba: ArrayLike<number>, out: Uint8Array, at: number) {
  for (let i = 0; i < WIDTH * HEIGHT; i++) {
    const v = ((rgba[i * 4]! & 0xf8) << 8) | ((rgba[i * 4 + 1]! & 0xfc) << 3) | (rgba[i * 4 + 2]! >> 3);
    out[at + i * 2] = v & 0xff;
    out[at + i * 2 + 1] = v >> 8;
  }
}

function base64(bytes: Uint8Array): string {
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text);
}

export interface Source {
  name: string;
  width: number;
  height: number;
  frames: Timed[];
  /** Самі кадри за номером із `frames`. */
  images: Map<number, ImageBitmap>;
  /** Скільки кадрів було у файлі. */
  original: number;
}

const shrink = (w: number, h: number) => {
  const k = Math.min(1, LARGEST / Math.max(w, h));
  return { resizeWidth: Math.max(1, Math.round(w * k)), resizeHeight: Math.max(1, Math.round(h * k)), resizeQuality: "high" as const };
};

/** Читає картинку або всі потрібні кадри гіфки. Помилка - файл не картинка. */
export async function open(file: File): Promise<Source> {
  if (typeof ImageDecoder === "undefined" || !(await ImageDecoder.isTypeSupported(file.type))) return still(file);
  const decoder = new ImageDecoder({ data: await file.arrayBuffer(), type: file.type });
  try {
    // Саме в такому порядку: без `ready` WebView2 ще не знає доріжок, і гіфка здається однією картинкою.
    await decoder.tracks.ready;
    await decoder.completed;
    const count = decoder.tracks.selectedTrack?.frameCount ?? 1;
    if (count <= 1) return await still(file);
    const delays: number[] = [];
    for (let i = 0; i < count; i++) {
      const { image } = await decoder.decode({ frameIndex: i });
      // Без затримки браузери показують кадр 100 мс.
      delays.push(Math.max(10, (image.duration ?? 0) / 1000) === 10 ? 100 : (image.duration ?? 0) / 1000);
      image.close();
    }
    const frames = fit(delays);
    const images = new Map<number, ImageBitmap>();
    let [width, height] = [0, 0];
    for (const { index } of frames) {
      if (images.has(index)) continue;
      const { image } = await decoder.decode({ frameIndex: index });
      [width, height] = [image.displayWidth, image.displayHeight];
      images.set(index, await createImageBitmap(image, shrink(width, height)));
      image.close();
    }
    return { name: file.name, width, height, frames, images, original: count };
  } finally {
    decoder.close();
  }
}

async function still(file: File): Promise<Source> {
  const full = await createImageBitmap(file);
  const image = await createImageBitmap(full, shrink(full.width, full.height));
  const { width, height } = full;
  full.close();
  return { name: file.name, width, height, frames: fit([MAX_DELAY]), images: new Map([[0, image]]), original: 1 };
}

export function draw(to: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D, source: Source, index: number, crop: Crop) {
  to.fillStyle = "#000";
  to.fillRect(0, 0, WIDTH, HEIGHT);
  const { left, top, width, height } = place(source.width, source.height, crop);
  to.imageSmoothingQuality = "high";
  to.drawImage(source.images.get(index)!, left, top, width, height);
}

/** Мініатюра першого кадру для бібліотеки, удвічі більша за її місце на екрані. */
export function thumb(source: Source, crop: Crop): string {
  const [full, small] = [document.createElement("canvas"), document.createElement("canvas")];
  [full.width, full.height, small.width, small.height] = [WIDTH, HEIGHT, 90, 160];
  draw(full.getContext("2d")!, source, source.frames[0]!.index, crop);
  const to = small.getContext("2d")!;
  to.imageSmoothingQuality = "high";
  to.drawImage(full, 0, 0, 90, 160);
  return small.toDataURL("image/webp", 0.8);
}

/** Те саме, що в перегляді, у вигляді, який приймає клавіатура. */
export function render(source: Source, crop: Crop): Picture {
  const canvas = new OffscreenCanvas(WIDTH, HEIGHT);
  const to = canvas.getContext("2d", { willReadFrequently: true })!;
  const pixels = new Uint8Array(source.frames.length * FRAME);
  source.frames.forEach(({ index }, i) => {
    draw(to, source, index, crop);
    rgb565(to.getImageData(0, 0, WIDTH, HEIGHT).data, pixels, i * FRAME);
  });
  return { delays: source.frames.map((f) => f.delay), pixels: base64(pixels) };
}

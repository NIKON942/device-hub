import { renderToString } from "react-dom/server";
import { expect, test } from "vitest";
import { App } from "./App";

test("порожнє вікно показує назву програми", () => {
  expect(renderToString(<App />)).toContain("Device Hub");
});

// The Rust root tested from TypeScript: `nsh test` runs this file in a headless runner it builds
// with the crate, and `open(".")` starts the root (`nsh.json` "root").
import { expect, open, test } from "nsh/test";

test("opens on the traffic screen and switches to the update screen", async () => {
  const app = await open(".", { locale: "en-US" });
  expect(app.texts()).toContain("Traffic");
  expect(app.texts()).toContain("Calls");
  await app.press("Update");
  expect(app.texts()).toContain("How we tell you");
});

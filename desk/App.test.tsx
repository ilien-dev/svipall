// The Rust root tested from TypeScript: `nsh test` runs this file in a headless runner it builds
// with the crate, and `open(".")` starts the root (`nsh.json` "root").
import { expect, open, test } from "nsh/test";

test("switches between traffic, set up and update", async () => {
  const app = await open(".", { locale: "en-US" });
  await app.press("Traffic");
  expect(app.texts()).toContain("CALLS");
  await app.press("Set up");
  expect(app.texts()).toContain("SET UP");
  await app.press("Update");
  expect(app.texts()).toContain("Check now");
});

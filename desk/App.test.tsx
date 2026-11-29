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

test("holds the header and the screens to a centered column on an ultra-wide window", async () => {
  const app = await open(".", { locale: "en-US", width: 3440, height: 1440 });
  for (const id of ["header", "content"]) {
    const box = await app.layout(`id:${id}`);
    expect(box).not.toBeNull();
    expect(box!.width).toBeLessThanOrEqual(1440);
    // Centered: the same space on both sides.
    expect(Math.abs(box!.x - (3440 - box!.x - box!.width))).toBeLessThan(2);
  }
});

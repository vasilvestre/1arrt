import { expect, test } from "@playwright/test";
import { boot, shot, stable } from "./lib.ts";

// The UI polls /version every 30s, so this test is inherently ~30s. The fake
// clock cannot skip it: rune schedules its wake-ups outside page timers.
test("a new server instance offers a reload, and Reload reloads onto it", async ({ page }) => {
  test.setTimeout(90_000);
  let calls = 0;
  await page.route("**/api/v1/version", async (route) => {
    const real = await (await route.fetch()).json();
    calls++;
    await route.fulfill({ json: { ...real, instance: calls === 1 ? real.instance : "restarted-elsewhere" } });
  });
  await boot(page, "?screen=Home");
  await page.mouse.move(900, 700);
  const before = await stable(page);

  await expect
    .poll(async () => !(await shot(page)).equals(before), { message: `banner appears (version polled ${calls}x)`, timeout: 45_000, intervals: [500] })
    .toBe(true);
  expect(calls).toBeGreaterThanOrEqual(2);

  const loaded = page.waitForEvent("load");
  await page.mouse.click(849, 60); // Reload
  await loaded;
  await expect(page.locator("canvas[data-rune-canvas]")).toBeVisible();
  // After reloading the UI has seen the new instance first, so the banner is gone.
  await page.mouse.move(900, 700);
  await expect.poll(async () => (await stable(page)).equals(before), { message: "banner gone after reload", timeout: 15_000 }).toBe(true);
});

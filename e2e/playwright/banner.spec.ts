import { expect, test } from "./fixtures.ts";
import { boot, shot, stable } from "./lib.ts";

// A real restart: the event stream drops, the browser reconnects by itself, and the
// first `server` event of the new connection carries a different instance id.
test("a restarted server offers a reload, and Reload reloads onto it", async ({ page, own }) => {
  await boot(page, "?screen=Home");
  await page.mouse.move(900, 700);
  const before = await stable(page);

  await own.restart();

  await expect
    .poll(async () => !(await shot(page)).equals(before), { message: "banner appears", timeout: 30_000, intervals: [500] })
    .toBe(true);

  const loaded = page.waitForEvent("load");
  await page.mouse.click(849, 60); // Reload
  await loaded;
  await expect(page.locator("canvas[data-rune-canvas]")).toBeVisible();
  // After reloading the UI has seen the new instance first, so the banner is gone.
  await page.mouse.move(900, 700);
  await expect.poll(async () => (await stable(page)).equals(before), { message: "banner gone after reload", timeout: 15_000 }).toBe(true);
});

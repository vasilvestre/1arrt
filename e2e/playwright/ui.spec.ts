import { expect, test } from "@playwright/test";
import { base, boot, changed, clickNav, deepLink, items, MAIN, NAV, POSTER, type Screen, settle, shot, stable } from "./lib.ts";

const away = (page: import("@playwright/test").Page) => page.mouse.move(900, 700); // park the pointer: no hover paint

const SCREENS = Object.keys(NAV).filter((s) => s !== "Login") as Screen[];

test("boots clean and fetches what the shell needs", async ({ page }) => {
  const seen: string[] = [];
  const { errors } = await boot(page, "?screen=Home", seen);
  expect(errors).toEqual([]);
  for (const path of ["/api/v1/capabilities", "/api/v1/items", "/api/v1/version", "/api/v1/tasks", "/api/v1/settings/access"]) {
    expect(seen.some((s) => s === `GET ${path}`), path).toBe(true);
  }
});

test("boots within budget and ships a sane bundle", async ({ page, request }) => {
  const t0 = Date.now();
  await boot(page);
  expect(Date.now() - t0, "first paint ms").toBeLessThan(10_000);
  const wasm = await request.get(`${base()}/app_bg.wasm`);
  expect((await wasm.body()).length, "wasm bytes").toBeLessThan(20 * 1024 * 1024);
  expect(wasm.headers()["content-type"]).toContain("wasm");
});

// Deep-link comparison costs a full reload per screen, so only the screens
// with distinct, data-backed content are compared pixel for pixel.
const DEEP: Screen[] = ["Home", "Library", "Settings", "Tasks", "Player", "Downloads"];

test("every sidebar entry paints; key screens equal their deep link", async ({ page }) => {
  await boot(page); // starts on the Login screen, so every click navigates
  const clicked = new Map<Screen, Buffer>();
  let previous = await stable(page);
  for (const s of SCREENS) {
    await clickNav(page, s);
    previous = await changed(page, previous, `clicking ${s}`);
    clicked.set(s, previous);
  }
  for (const s of DEEP) {
    expect((await deepLink(page, s)).equals(clicked.get(s)!), `${s} deep link == click`).toBe(true);
  }
  expect((page as any).__errors).toEqual([]);
});

test("keyboard shortcuts navigate like the sidebar", async ({ page }) => {
  await boot(page, "?screen=Home");
  const keys: [string, Screen][] = [["l", "Library"], ["s", "Settings"], ["t", "Tasks"], ["h", "Home"]];
  const pressed = new Map<Screen, Buffer>();
  let previous = await stable(page);
  for (const [k, screen] of keys) {
    await page.keyboard.press(`Control+${k}`);
    previous = await changed(page, previous, `Ctrl+${k.toUpperCase()}`);
    pressed.set(screen, previous);
  }
  for (const [screen, b] of pressed) {
    expect((await deepLink(page, screen)).equals(b), `${screen} shortcut == deep link`).toBe(true);
  }
});

test("library filters narrow the grid", async ({ page }) => {
  await boot(page, "?screen=Library");
  const slot = (n: number) => ({ x: 272 + 144 * n, y: 161, width: 128, height: 184 });
  const blank = { x: 900, y: 161, width: 128, height: 184 };
  const filled = async (n: number) => !(await stable(page, slot(n))).equals(await stable(page, blank));
  await away(page);
  const all = await stable(page);
  expect([await filled(0), await filled(1), await filled(2)]).toEqual([true, true, true]);

  await page.mouse.click(352, 125); // Movies
  await away(page);
  await changed(page, all, "Movies filter");
  expect([await filled(0), await filled(1), await filled(2)]).toEqual([true, false, false]);

  await page.mouse.click(424, 125); // Series
  await away(page);
  await expect.poll(async () => (await filled(0)) && (await filled(1)) && !(await filled(2))).toBe(true);

  await page.mouse.click(291, 125); // All
  await away(page);
  await expect.poll(async () => (await stable(page)).equals(all), { message: "All restores the grid" }).toBe(true);
});

test("selecting a card shows the bulk actions and clearing hides them", async ({ page }) => {
  await boot(page, "?screen=Library");
  await away(page);
  const before = await stable(page);
  await page.mouse.click(335, 250);
  await away(page);
  await changed(page, before, "selecting a card");
  await page.mouse.click(815, 173); // Clear selection
  await away(page);
  await expect.poll(async () => (await stable(page)).equals(before), { message: "selection cleared" }).toBe(true);
});

test("opening a poster shows the detail and monitor mode persists server-side", async ({ page }) => {
  const seen: string[] = [];
  await boot(page, "?screen=Home", seen);
  const movie = (await items()).find((i) => i.kind === "Movie")!;
  await page.mouse.click(POSTER[0].x, POSTER[0].y);
  await away(page);
  await changed(page, await shot(page), "opening the detail").catch(() => {});
  const detail = await stable(page);
  await page.mouse.click(765, 271); // monitor mode: none
  await expect.poll(() => seen.some((s) => s === `POST /api/v1/items/${movie.id}/monitor`)).toBe(true);
  await expect
    .poll(async () => (await items()).find((i) => i.id === movie.id)!.monitor_mode)
    .toBe("none");
  await expect.poll(async () => !(await shot(page)).equals(detail)).toBe(true);
  await page.mouse.click(518, 271); // back to all
  await expect
    .poll(async () => (await items()).find((i) => i.id === movie.id)!.monitor_mode)
    .toBe("all");
});

test("French and Spanish switch the labels", async ({ page }) => {
  const shots: Buffer[] = [];
  for (const lang of ["?screen=Home", "?lang=fr", "?lang=es"]) {
    const { errors } = await boot(page, lang);
    expect(errors).toEqual([]);
    shots.push(await page.screenshot());
  }
  expect(shots[0].equals(shots[1])).toBe(false);
  expect(shots[1].equals(shots[2])).toBe(false);
});

test("a narrow phone viewport still paints", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const { errors } = await boot(page, "?screen=Home");
  expect(errors).toEqual([]);
  expect((await page.screenshot()).length).toBeGreaterThan(5_000);
});

test("UI survives the API being down", async ({ page }) => {
  await page.route("**/api/**", (r) => r.abort());
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.goto(`${base()}/?screen=Library`);
  await expect(page.locator("canvas[data-rune-canvas]")).toBeVisible();
  await settle(page, 1200);
  expect(errors).toEqual([]);
  expect((await shot(page)).length).toBeGreaterThan(3_000);
  void MAIN;
});

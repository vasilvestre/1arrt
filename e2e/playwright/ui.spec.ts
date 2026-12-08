import { expect, test } from "./fixtures.ts";
import { base, boot, changed, clickNav, deepLink, items, MAIN, NAV, POSTER, type Screen, settle, shot, stable, WATCH_KEYS as WATCH_KEYS_FOR_TEST } from "./lib.ts";

const away = (page: import("@playwright/test").Page) => page.mouse.move(900, 700); // park the pointer: no hover paint

const SCREENS = [...Object.keys(NAV), ...Object.keys(WATCH_KEYS_FOR_TEST)].filter((s) => s !== "Login") as Screen[];

test("boots clean and fetches what the shell needs", async ({ page }) => {
  const seen: string[] = [];
  const { errors } = await boot(page, "?screen=Home", seen);
  expect(errors).toEqual([]);
  for (const path of ["/api/v1/capabilities", "/api/v1/items", "/api/v1/events", "/api/v1/tasks", "/api/v1/settings/access"]) {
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
const DEEP: Screen[] = ["Home", "Library", "Settings", "Tasks", "Downloads"];

// A private server: other tests play media, which changes Home and the card captions.
test("every sidebar entry paints; key screens equal their deep link", async ({ page, own: _ }) => {
  await boot(page, "?screen=Settings"); // Settings is clicked last, so every click navigates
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

// A private server: other tests play media, which changes Home and the card captions.
test("library filters and search narrow the grid", async ({ page, own: _ }) => {
  await boot(page, "?screen=Library");
  // Two tiles: the movie, then the series with its episodes grouped.
  const slot = (n: number) => ({ x: 272 + 156 * n, y: 165, width: 140, height: 210 });
  const blank = { x: 900, y: 165, width: 140, height: 210 };
  const filled = async (n: number) => !(await stable(page, slot(n))).equals(await stable(page, blank));
  await away(page);
  const all = await stable(page);
  expect([await filled(0), await filled(1), await filled(2)]).toEqual([true, true, false]);

  await page.mouse.click(640, 127); // Movies
  await away(page);
  await changed(page, all, "Movies filter");
  expect([await filled(0), await filled(1)]).toEqual([true, false]);

  await page.mouse.click(579, 127); // All
  await away(page);
  await expect.poll(async () => (await stable(page)).equals(all), { message: "All restores the grid" }).toBe(true);

  await page.mouse.click(400, 127); // search field
  await page.keyboard.type("show");
  await away(page);
  await expect.poll(async () => (await filled(0)) && !(await filled(1)), { message: "search keeps the series" }).toBe(true);
});

// TMDB is faked in the page: the test server has no API key.
const RED_PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==", "base64");

test("library cards show posters and a search offers TMDB titles to request", async ({ page, own: _ }) => {
  await page.route("**/fake-poster.png", (r) => r.fulfill({ contentType: "image/png", body: RED_PNG }));
  await page.route("**/api/v1/metadata/movie/search*", (r) =>
    r.fulfill({ json: [{ title: "Dune", year: 2021, overview: "", poster: { url: "/fake-poster.png" }, ids: { tmdb: 1 } }] }),
  );
  await page.route("**/api/v1/metadata/series/search*", (r) => r.fulfill({ json: [] }));
  await page.route("**/api/v1/items/*/poster", (r) => r.fulfill({ contentType: "image/png", body: RED_PNG }));
  await page.route("**/api/v1/capabilities", async (r) => {
    const json = await (await r.fetch()).json();
    await r.fulfill({ json: { ...json, tmdb_configured: true } });
  });
  const seen: string[] = [];
  await boot(page, "?screen=Library", seen);
  // Library cards carry their poster too.
  await expect.poll(() => page.locator('img[data-rune-web-image][src*="/poster"]').count()).toBe(2);
  await page.mouse.click(400, 127); // search field
  await page.keyboard.type("dune");
  await away(page);
  // The poster loads over the result card.
  const poster = page.locator('img[data-rune-web-image][src$="/fake-poster.png"]');
  await expect.poll(() => poster.evaluate((img: HTMLImageElement) => img.naturalWidth).catch(() => 0), { message: "TMDB poster shown" }).toBe(1);
  const before = await stable(page);
  await page.mouse.click(342, 479); // Request
  await expect.poll(() => seen.filter((s) => /POST \/api\/v1\/requests(\/\d+\/approve)?$/.test(s)).length).toBe(2);
  const requests = await (await fetch(`${base()}/api/v1/requests`)).json();
  expect(requests.map((r: { title: string; kind: string }) => [r.title, r.kind])).toContainEqual(["Dune", "movie"]);
  await away(page);
  await changed(page, before, "the button turns into the request status");
});

// A private server: other tests play media, which changes Home and the card captions.
test("Select mode shows the bulk actions and clearing hides them", async ({ page, own: _ }) => {
  await boot(page, "?screen=Library");
  await page.mouse.click(919, 127); // Select
  await away(page);
  const before = await stable(page);
  await page.mouse.click(341, 270);
  await away(page);
  await changed(page, before, "selecting a card");
  await page.mouse.click(815, 177); // Clear selection
  await away(page);
  await expect.poll(async () => (await stable(page)).equals(before), { message: "selection cleared" }).toBe(true);
});

// A private server: other tests play media, which changes Home and the card captions.
test("opening a poster shows the movie page and monitor mode persists server-side", async ({ page, own: _ }) => {
  const seen: string[] = [];
  await boot(page, "?screen=Home", seen);
  const movie = (await items()).find((i) => i.kind === "Movie")!;
  await page.mouse.click(POSTER[0].x, POSTER[0].y);
  await expect.poll(() => page.url()).toContain(`screen=Detail&item=${movie.id}`);
  await away(page);
  const detail = await stable(page);
  await page.mouse.click(557, 494); // monitor mode: none
  await expect.poll(() => seen.some((s) => s === `POST /api/v1/items/${movie.id}/monitor`)).toBe(true);
  await expect
    .poll(async () => (await items()).find((i) => i.id === movie.id)!.monitor_mode)
    .toBe("none");
  await expect.poll(async () => !(await shot(page)).equals(detail)).toBe(true);
  await page.mouse.click(311, 494); // back to all
  await expect
    .poll(async () => (await items()).find((i) => i.id === movie.id)!.monitor_mode)
    .toBe("all");
});

// A private server: other tests play media, which changes Home and the card captions.
test("a series opens its episode list; watching marks the episode on the server", async ({ page, own: _ }) => {
  await boot(page, "?screen=Home");
  const pilot = (await items()).find((i) => i.title.includes("S01E01"))!;
  await page.mouse.click(POSTER[1].x, POSTER[1].y);
  await expect.poll(() => page.url()).toContain("screen=Seasons");
  await page.mouse.click(1096, 468); // Mark watched, on the pilot row
  await expect.poll(async () => (await items()).find((i: any) => i.id === pilot.id) as any).toMatchObject({ watched: true });
  await page.mouse.click(1096, 468); // Mark unwatched
  await expect.poll(async () => (await items()).find((i: any) => i.id === pilot.id) as any).toMatchObject({ watched: false });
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

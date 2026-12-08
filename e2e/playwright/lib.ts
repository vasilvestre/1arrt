// Helpers for driving the rune canvas UI. There is no DOM to query, so tests
// use three oracles: the API calls the UI makes, the <video> element, and
// pixels (a click that navigates must paint what the deep link paints).
import { expect, type Page } from "@playwright/test";

export const base = () => process.env.ONERARRT_BASE_URL!;

/** Sidebar rows at the default 1200x800 viewport: 28 pt rows, 30 pt pitch, 2 pt gaps. */
export const NAV = {
  Discover: 72, Requests: 102, Search: 132, Wanted: 162,
  Calendar: 192, Downloads: 222, Collections: 283, Studios: 313, Subtitles: 343,
  "Import Lists": 373, Tasks: 434, History: 464, Settings: 494,
} as const;

/**
 * Home and Library are Watch screens: they sit on the toolbar's segmented switch, not in the
 * sidebar, so they are reached the way the app binds them, with the Command/Ctrl chords.
 */
export const WATCH_KEYS: Partial<Record<string, string>> = { Home: "h", Library: "l" };
export type Screen = keyof typeof NAV | keyof typeof WATCH_KEYS;

/** Everything right of the sidebar: what a screen actually paints. */
export const MAIN = { x: 250, y: 0, width: 950, height: 800 };

export type Boot = { errors: string[] };

/** Opens the app and waits until the wasm has painted its first frame. */
export async function boot(page: Page, query = "", seen?: string[]): Promise<Boot> {
  // stable() is declared below; hoisted function declarations make this fine.
  const errors = ((page as any).__errors ??= [] as string[]);
  if (!(page as any).__wired) {
    (page as any).__wired = true;
    page.on("pageerror", (e) => errors.push(String(e)));
    page.on("console", (m) => {
      // The favicon 404 is the browser, not the app.
      if (m.type() === "error" && !m.text().includes("404")) errors.push(m.text());
    });
  }
  if (seen) page.on("request", (r) => seen.push(`${r.method()} ${new URL(r.url()).pathname}`));
  await page.goto(`${base()}/${query}`);
  try {
    await expect(page.locator("canvas[data-rune-canvas]")).toBeVisible();
    await expect(page.locator("#status")).toHaveCount(0);
  } catch (e) {
    throw new Error(`app did not start: ${await page.locator("#status").textContent().catch(() => "?")} errors=${JSON.stringify(errors)}\n${e}`);
  }
  await settle(page);
  await stable(page);
  return { errors };
}

/** Lets startup fetches land and the canvas repaint. */
export async function settle(page: Page, ms = 600) {
  await page.waitForLoadState("networkidle");
  await page.waitForTimeout(ms);
}

export const shot = (page: Page, clip = MAIN) => page.screenshot({ clip });

/** Waits until two consecutive frames are pixel-identical, then returns it.
 * Replaces fixed sleeps: data loads and animations finish when pixels stop moving. */
export async function stable(page: Page, clip = MAIN, timeout = 8000): Promise<Buffer> {
  const end = Date.now() + timeout;
  let a = await shot(page, clip);
  for (;;) {
    await page.waitForTimeout(120);
    const b = await shot(page, clip);
    if (a.equals(b)) return b;
    if (Date.now() > end) throw new Error("screen never stopped changing");
    a = b;
  }
}

/** Clicks/presses, then returns the first stable frame that differs from `from`. */
export async function changed(page: Page, from: Buffer, what: string, clip = MAIN): Promise<Buffer> {
  await expect.poll(async () => !(await shot(page, clip)).equals(from), { message: what }).toBe(true);
  return stable(page, clip);
}

/** Resolves once the main area paints exactly like `ref`. */
export async function expectPaints(page: Page, ref: Buffer, message?: string) {
  await expect
    .poll(async () => (await shot(page)).equals(ref), { message, timeout: 8000 })
    .toBe(true);
}

export const clickNav = (page: Page, screen: Screen) => {
  const chord = WATCH_KEYS[screen];
  if (chord) {
    // The app only handles these behind Command/Ctrl, so a bare letter would do nothing.
    return page.keyboard.press(`${process.platform === "darwin" ? "Meta" : "Control"}+${chord}`);
  }
  return page.mouse.click(120, NAV[screen as keyof typeof NAV]);
};

/** Home cards on a fresh library at 1200x800, Recently added row: the movie, then the series. */
export const POSTER = [{ x: 341, y: 305 }, { x: 497, y: 305 }];

export type Item = { id: string; kind: string; title: string; monitor_mode: string };
export async function items(): Promise<Item[]> {
  return (await (await fetch(`${base()}/api/v1/items`)).json()) as Item[];
}

/** Opens the Test Movie page from Library (sorted by title, so it is the first card) and presses Play. */
export async function playMovie(page: Page, seen?: string[]) {
  await boot(page, "?screen=Library", seen);
  await page.mouse.click(341, 259);
  await page.waitForTimeout(500);
  await page.mouse.click(528, 199);
  await expect.poll(() => page.evaluate(() => !!(window as any).__onerarrtVideo)).toBe(true);
}

export const video = (page: Page) =>
  page.evaluate(() => {
    // Rune's Player keeps its <video> out of the DOM; the app publishes it here.
    const v = (window as any).__onerarrtVideo as HTMLVideoElement | undefined;
    return v && { t: v.currentTime, paused: v.paused, d: v.duration, rate: v.playbackRate, rs: v.readyState, ended: v.ended, src: v.currentSrc };
  });

/** Navigates the same page to a deep link and returns what it paints. */
export async function deepLink(page: Page, screen: Screen, query = ""): Promise<Buffer> {
  await boot(page, `?screen=${encodeURIComponent(screen)}${query}`);
  return shot(page);
}

/** Click the control the accessibility mirror names `name` (the canvas draws it there).
 * `which` picks among several with that name, in page order. */
export async function press(page: Page, role: "button" | "textbox", name: string | RegExp, which = 0) {
  const target = page.getByRole(role, { name, exact: typeof name === "string" }).nth(which);
  await expect(target).toBeAttached();
  await stable(page, { x: 0, y: 0, ...page.viewportSize()! }); // let layout animations finish
  const box = (await target.boundingBox())!;
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
}

/** Replace the text of the field labelled `name`. */
export async function fillField(page: Page, name: string, text: string) {
  await press(page, "textbox", name);
  await page.keyboard.press("Control+A");
  await page.keyboard.type(text);
}

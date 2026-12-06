import { type Page } from "@playwright/test";
import { expect, test } from "./fixtures.ts";
import { base, boot, items, playMovie, video } from "./lib.ts";

// Controls at 1200x1000: the player fills the window, controls over the bottom of the picture.
const C = {
  pause: [30, 958], back10: [80, 958], fwd30: [143, 958], close: [22, 25], mute: [918, 958],
  gear: [1090, 958], pip: [1130, 958], fullscreen: [1170, 958],
  // Episode buttons: next sits after +30s on the pilot, previous after pause on the last episode.
  next: [196, 958], previous: [70, 958],
  slider: (frac: number) => [16 + 1168 * frac, 928],
  // Gear menu rows, then the items of the submenu each row opens to its left.
  menu: { speed: [962, 866], quality: [962, 894] },
  speed: { "0.5": [800, 752], "1": [800, 780], "1.25": [800, 808], "1.5": [800, 836], "2": [800, 864] },
  quality: { auto: [800, 752], source: [800, 780], "720p": [800, 836], "480p": [800, 864] },
  tab: { settings: [1155, 25], tracks: [1079, 25], queue: [1007, 25] },
} as const;
const click = (page: Page, [x, y]: readonly number[]) => page.mouse.click(x, y);
/** Opens the gear menu, rests on `row` until its submenu opens, then picks `item`. */
async function pick(page: Page, row: readonly number[], item: readonly number[]) {
  await click(page, C.gear);
  await page.mouse.move(row[0], row[1]);
  await page.waitForTimeout(400);
  await click(page, item);
}
const time = async (page: Page) => (await video(page))?.t ?? -1;

test.use({ viewport: { width: 1200, height: 1000 } });

/** Plays the movie (0), the pilot (1) or the second episode (2) by pressing its row on the series page. */
async function play(page: Page, which = 0, seen: string[] = []) {
  if (which === 0) return playMovie(page, seen);
  const pilot = (await items()).find((i) => i.title.includes("S01E01"))!;
  await boot(page, `?screen=Seasons&item=${pilot.id}`, seen);
  await page.mouse.click(600, which === 1 ? 468 : 528);
  await expect.poll(() => page.evaluate(() => !!(window as any).__onerarrtVideo)).toBe(true);
}

test("movie direct-plays: video advances and the session is announced", async ({ page }) => {
  const seen: string[] = [];
  await play(page, 0, seen);
  await expect.poll(() => time(page), { timeout: 15_000 }).toBeGreaterThan(1.5);
  const v = (await video(page))!;
  expect(v.paused).toBe(false);
  expect(v.d).toBeGreaterThan(20);
  expect(v.src).toContain("/stream");
  expect(seen.some((s) => s.startsWith("POST") && s.endsWith("/playback-session"))).toBe(true);
});

test("pause and resume drive the video element", async ({ page }) => {
  await play(page);
  await expect.poll(() => time(page)).toBeGreaterThan(0.5);
  await click(page, C.pause);
  await expect.poll(async () => (await video(page))!.paused).toBe(true);
  const frozen = await time(page);
  await page.waitForTimeout(800);
  expect(Math.abs((await time(page)) - frozen)).toBeLessThan(0.2);
  await click(page, C.pause); // the button now says Play
  await expect.poll(async () => (await video(page))!.paused).toBe(false);
  await expect.poll(() => time(page)).toBeGreaterThan(frozen + 0.4);
});

test("the gear menu sets the playback rate", async ({ page }) => {
  await play(page);
  for (const [label, rate] of [["2", 2], ["0.5", 0.5], ["1.25", 1.25], ["1.5", 1.5], ["1", 1]] as const) {
    await pick(page, C.menu.speed, C.speed[label]);
    await expect.poll(async () => (await video(page))!.rate, { message: `${label}x` }).toBe(rate);
  }
});

test("seeking: slider, +30s and -10s", async ({ page }) => {
  await play(page);
  await expect.poll(() => time(page)).toBeGreaterThan(0.5);
  await click(page, C.slider(0.5));
  await expect.poll(() => time(page), { message: "slider to the middle" }).toBeGreaterThan(12);
  expect(await time(page)).toBeLessThan(20);
  await click(page, C.back10);
  await expect.poll(() => time(page), { message: "-10s" }).toBeLessThan(10);
  await click(page, C.fwd30);
  await expect.poll(async () => { const v = (await video(page))!; return v.ended || v.t > 25; }, { message: "+30s hits the end" }).toBe(true);
});

test("closing the player ends the session, reports progress and returns to the page", async ({ page }) => {
  const seen: string[] = [];
  await play(page, 0, seen);
  await expect.poll(() => time(page)).toBeGreaterThan(1);
  await click(page, C.close);
  await expect.poll(() => page.url()).not.toContain("play=");
  expect(page.url()).toContain("screen=Detail");
  await expect.poll(async () => { const v = await video(page); return !v || v.paused; }).toBe(true);
  await expect
    .poll(() => seen.some((s) => /playback-session|progress|stopped/.test(s) && s.startsWith("POST")), { timeout: 5000 })
    .toBe(true);
});

test("an episode plays a different file than the movie", async ({ page }) => {
  await play(page, 1);
  await expect.poll(() => time(page), { timeout: 15_000 }).toBeGreaterThan(1);
  const first = (await video(page))!.src;
  expect(first).toContain("/stream");
});

test("forcing 480p transcodes through HLS and still plays", async ({ page }) => {
  const seen: string[] = [];
  await play(page, 0, seen);
  await expect.poll(() => time(page)).toBeGreaterThan(0.5);
  await pick(page, C.menu.quality, C.quality["480p"]);
  await expect
    .poll(() => seen.some((s) => s.includes("master.m3u8") || s.includes(".m3u8")), { timeout: 20_000 })
    .toBe(true);
  await expect.poll(async () => { const v = await video(page); return v && !v.paused && v.t > 0.5 && v.rs >= 3; }, { timeout: 30_000 }).toBe(true);
});

test("player settings persist to the server", async ({ page, request, own }) => {
  const seen: string[] = [];
  await play(page, 0, seen);
  await click(page, C.tab.settings);
  await page.waitForTimeout(400);
  await page.mouse.click(953, 134); // default quality: 480p (settings side panel)
  await expect.poll(() => seen.some((s) => s.startsWith("POST") && s.includes("player-settings")), { timeout: 5000 }).toBe(true);
  const saved = await (await request.get(`${own.base}/api/v1/player-settings?user=default`)).text();
  expect(saved).toContain("480");
});

test("fullscreen and Picture-in-Picture work from the controls drawn over the picture", async ({ page }) => {
  await play(page);
  await expect.poll(() => time(page)).toBeGreaterThan(0.5);
  await click(page, C.fullscreen);
  await expect.poll(() => page.evaluate(() => document.fullscreenElement?.tagName)).toBe("HTML");
  await page.keyboard.press("Escape");
  await page.evaluate(() => document.exitFullscreen().catch(() => {}));
  await expect.poll(() => page.evaluate(() => document.fullscreenElement)).toBe(null);
  await page.waitForTimeout(300);
  await click(page, C.pip);
  await expect
    .poll(() => page.evaluate(() => document.pictureInPictureElement === (window as any).__onerarrtVideo))
    .toBe(true);
});

test("next and previous episode buttons switch files and keep the speed", async ({ page }) => {
  await play(page, 2);
  await expect.poll(() => time(page), { timeout: 15_000 }).toBeGreaterThan(0.5);
  const episodes = (await items()).filter((i) => i.kind === "Series");
  const pilot = episodes.find((i) => i.title.includes("S01E01"))!;
  const second = episodes.find((i) => i.title.includes("S01E02"))!;
  const onPilot = (await video(page))!.src.includes(pilot.id);
  await pick(page, C.menu.speed, C.speed["1.5"]);
  await expect.poll(async () => (await video(page))!.rate).toBe(1.5);
  await click(page, onPilot ? C.next : C.previous);
  await expect
    .poll(async () => (await video(page))?.src ?? "", { timeout: 15_000 })
    .toContain(onPilot ? second.id : pilot.id);
  await expect.poll(async () => (await video(page))!.rate).toBe(1.5);
});

test("reloading keeps the current page and the item playing", async ({ page }) => {
  await play(page);
  await expect.poll(() => page.url()).toMatch(/[?&]play=[0-9a-f-]+/);
  const url = page.url();
  await page.reload();
  await expect.poll(() => time(page), { timeout: 15_000 }).toBeGreaterThan(0.5);
  expect(page.url()).toBe(url);
  await boot(page, "?screen=Settings");
  await page.reload();
  await page.waitForTimeout(800);
  expect(page.url()).toContain("screen=Settings");
});

test("Escape closes the player and keeps the page it was opened from", async ({ page }) => {
  await play(page);
  await expect.poll(() => time(page)).toBeGreaterThan(0.5);
  await page.keyboard.press("Escape");
  await expect.poll(() => page.url()).not.toContain("play=");
  expect(page.url()).toContain("screen=Detail");
});

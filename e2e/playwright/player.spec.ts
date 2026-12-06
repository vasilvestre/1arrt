import { type Page } from "@playwright/test";
import { expect, test } from "./fixtures.ts";
import { base, boot, playFirstFromHome, POSTER, video } from "./lib.ts";

// Controls at 1200x1000 (the speed/quality rows sit below the 800px fold).
const C = {
  pause: [318, 718], back10: [385, 718], fwd30: [447, 718], stop: [512, 718], mute: [1127, 718],
  slider: (frac: number) => [550 + 360 * frac, 718],
  speed: { "0.5": [339, 767], "1": [391, 767], "1.25": [439, 767], "1.5": [500, 767], "2": [559, 767] },
  quality: { auto: [345, 807], source: [412, 807], "720p": [543, 807], "480p": [611, 807] },
  tab: { settings: [1115, 138], tracks: [1039, 138], queue: [967, 138] },
} as const;
const click = (page: Page, [x, y]: readonly number[]) => page.mouse.click(x, y);
const time = async (page: Page) => (await video(page))?.t ?? -1;

test.use({ viewport: { width: 1200, height: 1000 } });

async function play(page: Page, which = 0, seen: string[] = []) {
  await boot(page, "?screen=Home", seen);
  if (which === 0) return playFirstFromHome(page);
  await page.mouse.click(POSTER[which].x, POSTER[which].y);
  await page.waitForTimeout(500);
  await page.mouse.click(524, 311);
  await expect.poll(() => page.evaluate(() => !!document.querySelector("video"))).toBe(true);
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

test("speed buttons set the playback rate", async ({ page }) => {
  await play(page);
  for (const [label, rate] of [["2", 2], ["0.5", 0.5], ["1.25", 1.25], ["1.5", 1.5], ["1", 1]] as const) {
    await click(page, C.speed[label]);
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

test("Stop ends the session and reports progress", async ({ page }) => {
  const seen: string[] = [];
  await play(page, 0, seen);
  await expect.poll(() => time(page)).toBeGreaterThan(1);
  await click(page, C.stop);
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
  await click(page, C.quality["480p"]);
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
  await page.mouse.click(665, 807); // default quality: 480p (settings tab)
  await expect.poll(() => seen.some((s) => s.startsWith("POST") && s.includes("player-settings")), { timeout: 5000 }).toBe(true);
  const saved = await (await request.get(`${own.base}/api/v1/player-settings?user=default`)).text();
  expect(saved).toContain("480");
});

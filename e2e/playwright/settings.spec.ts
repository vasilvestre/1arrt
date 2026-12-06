import { expect, test } from "./fixtures.ts";
import { boot, fillField, press, settle } from "./lib.ts";
import { createServer } from "node:http";

// A stand-in for TMDB: /configuration accepts one key. Servers started after this
// (the `own` fixture) inherit the address.
const tmdb = createServer((req, res) => {
  const ok = req.url?.startsWith("/configuration?") && req.url.includes("api_key=good-key");
  res.writeHead(ok ? 200 : 401, { "content-type": "application/json" });
  res.end(ok ? '{"images":{}}' : '{"status_code":7}');
});
test.beforeAll(async () => {
  await new Promise<void>((resolve) => tmdb.listen(0, "127.0.0.1", resolve));
  const address = tmdb.address();
  if (address && typeof address === "object") {
    process.env.ONERARRT_TMDB_BASE_URL = `http://127.0.0.1:${address.port}`;
  }
});
test.afterAll(() => tmdb.close());

test("remote access: saving from the UI applies at once, reset returns to the file", async ({ page, request, own }) => {
  const seen: string[] = [];
  await boot(page, "?screen=Settings&section=access", seen);

  await fillField(page, "Allowed IPs / CIDRs (empty = no filter)", "10.0.0.0/8, 100.64.0.0/10");
  await fillField(page, "Basic auth user (empty = off)", "remote");
  await fillField(page, "Basic auth password (empty = keep current)", "correct-horse-battery");
  await press(page, "button", "Save and apply");
  await expect.poll(() => seen.includes("POST /api/v1/settings/access")).toBe(true);

  const url = `${own.base}/api/v1/settings/access`;
  await expect
    .poll(async () => JSON.stringify(await (await request.get(url)).json()))
    .toContain("100.64.0.0/10");
  const raw = await (await request.get(url)).text();
  expect(raw).toContain("remote");
  expect(raw, "the password and its hash never come back").not.toMatch(/correct-horse|argon2/);
  // This machine can always fix a mistake: loopback is never locked out.
  expect((await request.get(`${own.base}/api/v1/items`)).status()).toBe(200);

  await press(page, "button", "Reset to config file");
  await expect.poll(() => seen.includes("POST /api/v1/settings/access/reset")).toBe(true);
  await expect
    .poll(async () => (await (await request.get(url)).text()).includes("100.64.0.0/10"))
    .toBe(false);
});

test("an unreachable listen address is refused and the server keeps serving", async ({ page, request, own }) => {
  const seen: string[] = [];
  await boot(page, "?screen=Settings&section=access", seen);
  await fillField(page, "Listen on (comma separated)", "999.1.1.1:99999"); // not an address
  await press(page, "button", "Save and apply");
  await expect.poll(() => seen.includes("POST /api/v1/settings/access")).toBe(true);
  await page.waitForTimeout(500);
  expect((await request.get(`${own.base}/api/v1/version`)).ok()).toBe(true);
  expect(JSON.stringify(await (await request.get(`${own.base}/api/v1/settings/access`)).json())).not.toContain("999.1.1.1");
});

test("adding an indexer from the form stores it and never echoes the key", async ({ page, request, own }) => {
  const seen: string[] = [];
  await boot(page, "?screen=Settings&section=indexers", seen);
  await fillField(page, "Name", "E2E Indexer");
  await fillField(page, "URL", "http://127.0.0.1:9/api");
  await fillField(page, "API key", "super-secret-key-123");
  await press(page, "button", "Add indexer");
  await expect.poll(() => seen.some((s) => s.startsWith("POST") && s.includes("/indexers"))).toBe(true);
  const listed = await (await request.get(`${own.base}/api/v1/indexers`)).text();
  expect(listed).toContain("E2E Indexer");
  expect(listed).not.toContain("super-secret-key-123");
});

test("Scan library from the Libraries settings runs a scan", async ({ page }) => {
  const seen: string[] = [];
  await boot(page, "?screen=Settings&section=libraries", seen);
  await press(page, "button", "Scan library");
  await expect.poll(() => seen.includes("POST /api/v1/scan")).toBe(true);
});

test("the settings list switches areas and keeps the area in the address", async ({ page }) => {
  await boot(page, "?screen=Settings");
  await press(page, "button", "Playback");
  await expect.poll(() => page.url()).toContain("section=playback");
  await press(page, "button", "Transcoding");
  await expect.poll(() => page.url()).toContain("section=transcoding");
  await page.reload();
  await settle(page);
  await expect(page.getByRole("button", { name: "Software (CPU)" })).toBeAttached();
});

test("playback and language choices are saved as they are pressed", async ({ page, request, own }) => {
  await boot(page, "?screen=Settings&section=playback");
  await press(page, "button", "Original");
  await press(page, "button", "Never");
  const prefs = async () => (await request.get(`${own.base}/api/v1/player-settings?user=default`)).json();
  await expect.poll(async () => (await prefs()).quality).toBe("source");
  await expect.poll(async () => (await prefs()).autoplay_next).toBe(false);

  await boot(page, "?screen=Settings&section=languages");
  await press(page, "button", "French", 0); // audio
  await press(page, "button", "English", 1); // subtitles
  await expect.poll(async () => (await prefs()).audio_language).toBe("fr");
  await expect.poll(async () => (await prefs()).subtitle_language).toBe("en");
});

test("choosing the software encoder is saved and used for new sessions", async ({ page, request, own }) => {
  await boot(page, "?screen=Settings&section=transcoding");
  await press(page, "button", "Software (CPU)");
  const url = `${own.base}/api/v1/settings/transcode`;
  await expect.poll(async () => (await (await request.get(url)).json()).encoder).toBe("libx264");
  expect((await (await request.get(`${own.base}/api/v1/system/encoders`)).json()).encoder).toBe("libx264");
  await press(page, "button", "Automatic");
  await expect.poll(async () => (await (await request.get(url)).json()).encoder).toBe("");
});

test("the setup walks through each step, saves the folders and scans", async ({ page, request, own }) => {
  const seen: string[] = [];
  await boot(page, "?screen=Settings", seen);
  await press(page, "button", "Run the setup again");
  await expect.poll(() => page.url()).toContain("screen=Setup");
  await press(page, "button", "Next"); // welcome
  await fillField(page, "Anime", "/srv/anime");
  await press(page, "button", "Next"); // folders
  await expect.poll(async () => (await (await request.get(`${own.base}/api/v1/roots`)).json()).anime).toBe("/srv/anime");
  // Metadata, languages, download client, indexers. The longer steps put Next below the fold.
  for (let step = 0; step < 4; step++) {
    await page.mouse.move(600, 400);
    await page.mouse.wheel(0, 2000);
    await settle(page, 300);
    await press(page, "button", "Next");
  }
  await press(page, "button", "Scan and start");
  await expect.poll(() => seen.includes("POST /api/v1/scan")).toBe(true);
  await expect.poll(() => page.url()).toContain("screen=Home");
});

test("a TMDB key pasted in Settings is checked, then turns posters on without a restart", async ({ page, request, own }) => {
  const seen: string[] = [];
  await boot(page, "?screen=Settings&section=general", seen);
  const url = `${own.base}/api/v1/settings/metadata`;

  await fillField(page, "TMDB API key", "wrong-key");
  await press(page, "button", "Connect");
  await expect.poll(() => seen.includes("POST /api/v1/settings/metadata")).toBe(true);
  await expect.poll(async () => (await (await request.get(url)).json()).tmdb_configured).toBe(false);

  await fillField(page, "TMDB API key", "good-key");
  await press(page, "button", "Connect");
  await expect.poll(async () => (await (await request.get(url)).json()).source).toBe("settings");
  expect(await (await request.get(url)).text()).not.toContain("good-key");
  await expect(page.getByRole("button", { name: "Remove saved key" })).toBeAttached();

  await press(page, "button", "Remove saved key");
  await expect.poll(async () => (await (await request.get(url)).json()).source).toBe("none");
});

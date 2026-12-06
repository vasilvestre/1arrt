import { type Page } from "@playwright/test";
import { expect, test } from "./fixtures.ts";
import { boot } from "./lib.ts";

async function fill(page: Page, x: number, y: number, text: string) {
  await page.mouse.click(x, y);
  await page.keyboard.press("Control+A");
  await page.keyboard.type(text);
}

/** Remote access card: scroll to the bottom, then back up so the whole card shows. */
async function scrollToRemoteAccess(page: Page) {
  await page.mouse.move(700, 400);
  await page.mouse.wheel(0, 9000);
  await page.waitForTimeout(400);
  await page.mouse.wheel(0, -350);
  await page.waitForTimeout(400);
}

test("remote access: saving from the UI applies at once, reset returns to the file", async ({ page, request, own }) => {
  const seen: string[] = [];
  await boot(page, "?screen=Settings", seen);
  await scrollToRemoteAccess(page);

  await fill(page, 570, 324, "10.0.0.0/8, 100.64.0.0/10"); // allowed IPs
  await fill(page, 570, 396, "remote"); // basic user
  await fill(page, 570, 432, "correct-horse-battery"); // basic password
  await page.mouse.click(350, 570); // Save and apply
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

  await page.mouse.click(484, 570); // Reset to config file
  await expect.poll(() => seen.includes("POST /api/v1/settings/access/reset")).toBe(true);
  await expect
    .poll(async () => (await (await request.get(url)).text()).includes("100.64.0.0/10"))
    .toBe(false);
});

test("an unreachable listen address is refused and the server keeps serving", async ({ page, request, own }) => {
  const seen: string[] = [];
  await boot(page, "?screen=Settings", seen);
  await scrollToRemoteAccess(page);
  await fill(page, 570, 288, "999.1.1.1:99999"); // not an address
  await page.mouse.click(350, 570);
  await expect.poll(() => seen.includes("POST /api/v1/settings/access")).toBe(true);
  await page.waitForTimeout(500);
  expect((await request.get(`${own.base}/api/v1/version`)).ok()).toBe(true);
  expect(JSON.stringify(await (await request.get(`${own.base}/api/v1/settings/access`)).json())).not.toContain("999.1.1.1");
});

test("adding an indexer from the form stores it and never echoes the key", async ({ page, request, own }) => {
  const seen: string[] = [];
  await boot(page, "?screen=Settings", seen);
  await fill(page, 570, 346, "E2E Indexer");
  await fill(page, 570, 433, "http://127.0.0.1:9/api");
  await fill(page, 570, 520, "super-secret-key-123");
  await page.mouse.click(340, 581); // Add indexer
  await expect.poll(() => seen.some((s) => s.startsWith("POST") && s.includes("/indexers"))).toBe(true);
  const listed = await (await request.get(`${own.base}/api/v1/indexers`)).text();
  expect(listed).toContain("E2E Indexer");
  expect(listed).not.toContain("super-secret-key-123");
});


test.describe("tall viewport", () => {
  test.use({ viewport: { width: 1200, height: 1000 } });
  test("Scan library from the UI runs a scan", async ({ page }) => {
    const seen: string[] = [];
    await boot(page, "?screen=Settings", seen);
    await page.mouse.click(339, 860);
    await expect.poll(() => seen.includes("POST /api/v1/scan")).toBe(true);
  });
});

import { expect, test } from "@playwright/test";

const base = process.env.ONERARRT_BASE_URL ?? "http://127.0.0.1:8096";

for (const [screen, heading] of [
  ["Home", "Home"],
  ["Library", "Library"],
  ["Settings", "Settings"],
  ["Tasks", "Tasks"],
  ["Requests", "Requests"],
] as const) {
  test(`renders the ${screen} screen`, async ({ page }) => {
    await page.goto(`${base}/?screen=${encodeURIComponent(screen)}`);
    await expect(page.locator("text=onerarrt").first()).toBeVisible();
    await expect(page.locator(`text=${heading}`).first()).toBeVisible();
  });
}

test("serves the app shell", async ({ request }) => {
  const response = await request.get(`${base}/`);
  expect(response.ok()).toBeTruthy();
  expect(await response.text()).toContain("app.js");
});

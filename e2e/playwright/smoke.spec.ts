import { expect, test, type APIRequestContext } from "@playwright/test";

const base = process.env.ONERARRT_BASE_URL ?? "http://127.0.0.1:8096";

/** Screens whose routes only exist in a build with the `arr` slice. */
const ARR_SCREENS = new Set(["Search", "Wanted", "Import Lists", "Downloads", "Requests"]);

async function capabilities(request: APIRequestContext): Promise<Record<string, boolean>> {
  const response = await request.get(`${base}/api/v1/capabilities`);
  if (!response.ok()) return {};
  const body = await response.json();
  return body.capabilities ?? {};
}

for (const [screen, heading] of [
  ["Home", "Home"],
  ["Library", "Library"],
  ["Settings", "Settings"],
  ["Tasks", "Tasks"],
  ["Requests", "Requests"],
] as const) {
  test(`renders the ${screen} screen`, async ({ page, request }) => {
    const caps = await capabilities(request);
    test.skip(
      ARR_SCREENS.has(screen) && !caps.arr,
      `${screen} needs the arr slice, which this build does not serve`,
    );
    await page.goto(`${base}/?screen=${encodeURIComponent(screen)}`);
    await expect(page.locator("text=onerarrt").first()).toBeVisible();
    await expect(page.locator(`text=${heading}`).first()).toBeVisible();
  });
}

test("navigation matches the build", async ({ page, request }) => {
  const caps = await capabilities(request);
  await page.goto(`${base}/`);
  await expect(page.locator("text=onerarrt").first()).toBeVisible();

  for (const screen of ["Library", "Settings", "Tasks"]) {
    await expect(page.locator(`text=${screen}`).first()).toBeVisible();
  }

  const downloads = page.locator("text=Downloads");
  if (caps.arr) {
    await expect(downloads.first()).toBeVisible();
  } else {
    await expect(downloads).toHaveCount(0);
  }
});

test("serves the app shell", async ({ request }) => {
  const response = await request.get(`${base}/`);
  expect(response.ok()).toBeTruthy();
  expect(await response.text()).toContain("app.js");
});

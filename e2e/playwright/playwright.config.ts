import { defineConfig } from "@playwright/test";

// The UI is a canvas. Headless Chrome only offers a software WebGPU adapter,
// which rune rejects, so it paints on the CPU: deterministic pixels, no GPU
// needed, which is what the screenshot comparisons rely on. Only one page per
// browser may be alive at a time (a second WebGPU page hangs newPage).
export default defineConfig({
  testDir: ".",
  testMatch: "*.spec.ts",
  fullyParallel: true,
  workers: process.env.CI ? 2 : 4,
  timeout: 60_000,
  expect: { timeout: 10_000 },
  reporter: [["list"]],
  globalSetup: "./global-setup.ts",
  use: {
    channel: "chrome",
    headless: true,
    viewport: { width: 1200, height: 800 },
    trace: "off",
    launchOptions: {
      args: [
        "--autoplay-policy=no-user-gesture-required",
      ],
    },
  },
});

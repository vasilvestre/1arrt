import { test as base } from "@playwright/test";
import { startServer, type Server } from "./server.ts";

/** `own` is a private server (own database) for tests that change settings or
 * restart it. Tests inside one worker run serially, so pointing the shared
 * base URL at it for the test's duration is safe. */
export const test = base.extend<{ own: Server }>({
  own: async ({}, use) => {
    const shared = process.env.ONERARRT_BASE_URL;
    const server = await startServer();
    process.env.ONERARRT_BASE_URL = server.base;
    try {
      await use(server);
    } finally {
      process.env.ONERARRT_BASE_URL = shared;
      await server.stop();
    }
  },
});
export { expect } from "@playwright/test";

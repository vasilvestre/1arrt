import { type Server, startServer } from "./server.ts";

let server: Server | undefined;

// One shared server for every read-only test; tests that mutate settings or
// restart the server start their own.
export default async function setup() {
  if (process.env.ONERARRT_BASE_URL) return;
  server = await startServer();
  process.env.ONERARRT_BASE_URL = server.base;
  return async () => server?.stop();
}

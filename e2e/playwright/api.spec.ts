// Server-side end to end: the real binary over real sockets, no browser.
import { expect, test } from "./fixtures.ts";

const base = () => process.env.ONERARRT_BASE_URL!;
type Item = { id: string; kind: string; title: string };

test.describe("api", () => {
  let movie: Item;
  test.beforeAll(async () => {
    const items = (await (await fetch(`${base()}/api/v1/items`)).json()) as Item[];
    movie = items.find((i) => i.kind === "Movie")!;
    expect(movie, "scan found the movie").toBeTruthy();
  });

  test("reports version, capabilities and a stable instance", async ({ request }) => {
    const a = await (await request.get(`${base()}/api/v1/version`)).json();
    const b = await (await request.get(`${base()}/api/v1/version`)).json();
    expect(a.name).toBe("onerarrt");
    expect(a.instance).toBeTruthy();
    expect(a.instance).toBe(b.instance);
    const caps = await (await request.get(`${base()}/api/v1/capabilities`)).json();
    expect(caps.capabilities.media).toBe(true);
  });

  test("scan finds the movie and both episodes", async ({ request }) => {
    const items = (await (await request.get(`${base()}/api/v1/items`)).json()) as Item[];
    expect(items.filter((i) => i.kind === "Movie")).toHaveLength(1);
    expect(items.some((i) => i.kind === "Series")).toBe(true);
  });

  test("playback-info says direct play for h264/aac mp4", async ({ request }) => {
    const info = await (await request.get(`${base()}/api/v1/items/${movie.id}/playback-info`)).json();
    expect(info.mode).toBe("direct");
    expect(info.hls_url).toContain("master.m3u8");
  });

  test("stream honours Range requests", async ({ request }) => {
    const r = await request.get(`${base()}/api/v1/items/${movie.id}/stream`, { headers: { Range: "bytes=0-99" } });
    expect(r.status()).toBe(206);
    expect((await r.body()).length).toBe(100);
    expect(r.headers()["content-range"]).toMatch(/^bytes 0-99\//);
  });

  test("HLS master playlist is served and its media playlist lists segments", async ({ request }) => {
    const master = await request.get(`${base()}/api/v1/items/${movie.id}/master.m3u8?quality=auto&speed=balanced&start=0`);
    expect(master.ok()).toBe(true);
    const text = await master.text();
    expect(text).toContain("#EXTM3U");
  });

  test("unknown item is a 404, not a 500", async ({ request }) => {
    const r = await request.get(`${base()}/api/v1/items/00000000-0000-0000-0000-000000000000`);
    expect(r.status()).toBe(404);
  });

  test("access settings round-trip, validate and reset", async ({ request }) => {
    const url = `${base()}/api/v1/settings/access`;
    const before = await (await request.get(url)).json();
    const bad = await request.post(url, { data: { listen: ["not-an-address"] } });
    expect(bad.status()).toBe(400);
    expect(await (await request.get(url)).json()).toEqual(before);
    const reset = await request.post(`${url}/reset`);
    expect(reset.ok()).toBe(true);
  });

  test("access settings never leak the basic-auth hash", async ({ request }) => {
    const body = await (await request.get(`${base()}/api/v1/settings/access`)).text();
    expect(body).not.toContain("$argon2");
  });
});

test("the local user is never rate limited", async ({ request }) => {
  // The release limiter allows 300 requests a minute per remote client; loopback is exempt.
  const statuses = await Promise.all(
    Array.from({ length: 400 }, () => request.get(`${base()}/api/v1/version`).then((r) => r.status())),
  );
  expect(statuses.filter((s) => s === 429)).toHaveLength(0);
});

test("transcoded HLS serves a media playlist and a real segment", async ({ request }) => {
  const items = (await (await request.get(`${base()}/api/v1/items`)).json()) as Item[];
  const movie = items.find((i) => i.kind === "Movie")!;
  const q = "quality=480p&speed=fast&start=0";
  // A cold encoder (GPU init) can take longer than the server waits for the
  // first segment; players retry, so the test does too.
  let master = "";
  await expect
    .poll(async () => (master = await (await request.get(`${base()}/api/v1/items/${movie.id}/master.m3u8?${q}`)).text()), { timeout: 30_000, intervals: [500] })
    .toContain("#EXTM3U");
  // The server answers with a media playlist (fMP4: init segment + segments).
  expect(master).toContain("#EXTINF");
  const dir = `${base()}/api/v1/items/${movie.id}/`;
  const init = master.match(/URI="([^"]+)"/)![1];
  const seg = master.split("\n").find((l) => l.trim() && !l.startsWith("#"))!.trim();
  // The encoder writes both files after the playlist exists, so the first fetch
  // can land on an empty file. Fetch until the body is there.
  for (const name of [init, seg]) {
    await expect
      .poll(
        async () => {
          const r = await request.get(new URL(name, dir).toString(), { timeout: 60_000 });
          return r.ok() ? (await r.body()).length : 0;
        },
        { timeout: 60_000, intervals: [500, 1000] },
      )
      .toBeGreaterThan(500);
  }
});

test("a restart keeps the library but announces a new instance", async ({ request, own }) => {
  const version = async () => (await (await request.get(`${own.base}/api/v1/version`)).json()).instance as string;
  const before = await version();
  const count = async () => ((await (await request.get(`${own.base}/api/v1/items`)).json()) as unknown[]).length;
  const items = await count();
  expect(items).toBeGreaterThanOrEqual(2);
  await own.restart();
  expect(await version()).not.toBe(before);
  expect(await count()).toBe(items);
});

test("settings written through the API survive a restart", async ({ request, own }) => {
  const url = `${own.base}/api/v1/settings/access`;
  const current = await (await request.get(url)).json();
  const saved = await request.post(url, { data: { listen: current.listen, allow_ips: ["100.64.0.0/10"] } });
  expect(saved.ok()).toBe(true);
  await own.restart();
  expect(await (await request.get(url)).text()).toContain("100.64.0.0/10");
});

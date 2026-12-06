// Spawns a real onerarrt on a free port with a throwaway database and a few
// ffmpeg-generated media files, so tests exercise the real binary end to end.
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs";
import net from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, "../..");
// Media is generated once and reused by every server and every run.
const mediaDir = path.join(here, ".cache", "media");

export type Server = { base: string; dir: string; stop: () => Promise<void>; restart: () => Promise<void> };

function binary(): string {
  if (process.env.ONERARRT_BIN) return process.env.ONERARRT_BIN;
  const cands = ["release", "debug"]
    .map((p) => path.join(repo, "target", p, "onerarrt"))
    .filter(existsSync);
  if (!cands.length) throw new Error("no onerarrt binary: run `cargo build --release` first");
  return cands.sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
}

function clip(file: string, seconds = 30) {
  if (existsSync(file)) return;
  mkdirSync(path.dirname(file), { recursive: true });
  execFileSync(
    "ffmpeg",
    ["-v", "error", "-y", "-f", "lavfi", "-i", `testsrc=duration=${seconds}:size=320x180:rate=15`,
     "-f", "lavfi", "-i", `sine=duration=${seconds}`, "-c:v", "libx264", "-preset", "ultrafast",
     "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", file],
  );
}

export function ensureMedia() {
  clip(path.join(mediaDir, "movies", "Test Movie (2024)", "Test Movie (2024).mp4"));
  clip(path.join(mediaDir, "tv", "Test Show", "Season 01", "Test Show - S01E01 - Pilot.mp4"));
  clip(path.join(mediaDir, "tv", "Test Show", "Season 01", "Test Show - S01E02 - Second.mp4"));
  return mediaDir;
}

function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const s = net.createServer();
    s.once("error", reject);
    s.listen(0, "127.0.0.1", () => {
      const { port } = s.address() as net.AddressInfo;
      s.close(() => resolve(port));
    });
  });
}

async function until<T>(what: string, fn: () => Promise<T | undefined | false>, ms = 30_000): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    try {
      const v = await fn();
      if (v) return v;
    } catch {}
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

export async function startServer(): Promise<Server> {
  const media = ensureMedia();
  const dir = mkdtempSync(path.join(tmpdir(), "onerarrt-e2e-"));
  const port = await freePort();
  const config = path.join(dir, "config.toml");
  writeFileSync(
    config,
    `bind = "127.0.0.1:${port}"\n[database]\npath = "${dir}/db.sqlite"\n` +
      `[roots]\nmovies = "${media}/movies"\ntv = "${media}/tv"\n`,
  );
  let child: ChildProcess;
  let stderr = "";
  const launch = async () => {
    child = spawn(binary(), ["serve", "--config", config], {
      stdio: ["ignore", "ignore", "pipe"],
      // Item ids derive from paths, so servers sharing media would share work dirs.
      env: { ...process.env, RUST_LOG: "warn", ONERARRT_TRANSCODE_DIR: path.join(dir, "transcode") },
    });
    child.stderr?.on("data", (d) => (stderr += d));
    await until("server start", async () => (await fetch(`${base}/api/v1/version`)).ok);
  };
  const base = `http://127.0.0.1:${port}`;
  const kill = async () => {
    child.kill("SIGTERM");
    await new Promise((r) => (child.exitCode !== null ? r(null) : child.once("exit", r)));
  };
  const stop = async () => {
    await kill();
    rmSync(dir, { recursive: true, force: true });
  };
  // Same database and port: what a user sees when the service restarts.
  const restart = async () => {
    await kill();
    await launch();
  };
  try {
    await launch();
    await fetch(`${base}/api/v1/scan`, { method: "POST" });
    await until("scan", async () => ((await (await fetch(`${base}/api/v1/items`)).json()) as unknown[]).length >= 2);
  } catch (e) {
    await stop();
    throw new Error(`${e}\n${stderr}`);
  }
  return { base, dir, stop, restart };
}

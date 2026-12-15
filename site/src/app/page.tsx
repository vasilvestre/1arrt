import Link from "next/link";

const replaced = [
  "Sonarr",
  "Radarr",
  "Lidarr",
  "Prowlarr",
  "Bazarr",
  "Overseerr",
  "Jellyfin",
];

const features = [
  {
    title: "One catalog",
    body: "Movies, series, episodes and music live in one SQLite database. Scan once, and the library, the requests and the player read the same rows.",
  },
  {
    title: "One config",
    body: "A single config.toml, with secrets in environment variables. No second database to migrate, no per-service url to keep in sync.",
  },
  {
    title: "One binary",
    body: "The server, the web UI and the API ship together. Linux, macOS and Windows builds, glibc and musl on Linux.",
  },
  {
    title: "Playback included",
    body: "Direct play when the browser handles the codecs, HLS transcode when it does not. Software encoding everywhere, NVIDIA hardware encoding validated.",
  },
  {
    title: "Your clients keep working",
    body: "The Jellyfin API surface covers browsing and playback, so Jellyfin apps connect to onerarrt. DLNA and SyncPlay work too.",
  },
  {
    title: "Built to be migrated to",
    body: "Import series, movies, indexers, quality profiles and watched state from the services you run today, then drop them one by one.",
  },
];

export default function Home() {
  return (
    <div className="w-full">
      <header className="w-full border-b border-neutral-border/60">
        <div className="mx-auto flex max-w-6xl items-center justify-between px-4 py-3">
          <Link href="/" className="text-lg font-semibold text-neutral-text">
            onerarrt
          </Link>
          <nav className="flex items-center gap-5 text-sm text-neutral-text-secondary">
            <Link href="/docs/" className="hover:text-brand-primary-text">
              Docs
            </Link>
            <Link href="/gallery/" className="hover:text-brand-primary-text">
              Gallery
            </Link>
            <a href="/demo/" className="hover:text-brand-primary-text">
              Live demo
            </a>
            <a
              href="https://github.com/vasilvestre/1arrt"
              className="hover:text-brand-primary-text"
            >
              GitHub
            </a>
          </nav>
        </div>
      </header>

      <main className="mx-auto max-w-6xl px-4">
        <section className="py-16">
          <p className="mb-3 text-sm font-medium uppercase tracking-wide text-brand-primary-text">
            One process, one index, one config
          </p>
          <h1 className="max-w-3xl text-4xl font-normal leading-tight text-neutral-text md:text-5xl">
            Your whole media stack, in one Rust binary.
          </h1>
          <p className="mt-5 max-w-2xl text-lg text-neutral-text-secondary">
            onerarrt replaces Sonarr, Radarr, Lidarr, Prowlarr, Bazarr,
            Overseerr and Jellyfin. The same process discovers releases,
            imports them and serves them to your players.
          </p>
          <div className="mt-8 flex flex-wrap gap-3">
            <a
              href="/demo/"
              className="rounded-md bg-brand-primary px-5 py-2.5 text-sm font-medium text-neutral-surface hover:bg-brand-primary-hover"
            >
              Open the live demo
            </a>
            <Link
              href="/docs/quickstart/"
              className="rounded-md border border-brand-primary px-5 py-2.5 text-sm font-medium text-brand-primary-text hover:bg-brand-primary/10"
            >
              Read the quickstart
            </Link>
            <Link
              href="/gallery/"
              className="rounded-md border border-neutral-border px-5 py-2.5 text-sm font-medium text-neutral-text hover:bg-neutral-background-secondary"
            >
              Component gallery
            </Link>
          </div>
        </section>

        <section className="border-t border-neutral-border/60 py-14">
          <h2 className="text-2xl text-neutral-text">Seven services, one process</h2>
          <div className="mt-4 flex flex-wrap gap-2">
            {replaced.map((name) => (
              <span
                key={name}
                className="rounded-full border border-neutral-border px-3 py-1 text-sm text-neutral-text-secondary"
              >
                {name}
              </span>
            ))}
          </div>
        </section>

        <section className="border-t border-neutral-border/60 py-14">
          <div className="grid gap-8 md:grid-cols-2 lg:grid-cols-3">
            {features.map((feature) => (
              <div key={feature.title}>
                <h3 className="mb-2 text-base font-medium text-neutral-text">
                  {feature.title}
                </h3>
                <p className="text-sm leading-relaxed text-neutral-text-secondary">
                  {feature.body}
                </p>
              </div>
            ))}
          </div>
        </section>
      </main>

      <footer className="mt-8 border-t border-neutral-border/60">
        <div className="mx-auto flex max-w-6xl flex-col gap-2 px-4 py-8 text-sm text-neutral-text-secondary md:flex-row md:items-center md:justify-between">
          <p>onerarrt. One Rust process for your media.</p>
          <div className="flex gap-4">
            <Link href="/docs/" className="hover:text-brand-primary-text">
              Docs
            </Link>
            <a
              href="https://github.com/vasilvestre/1arrt/releases"
              className="hover:text-brand-primary-text"
            >
              Releases
            </a>
            <a
              href="https://github.com/vasilvestre/1arrt"
              className="hover:text-brand-primary-text"
            >
              Source
            </a>
            <a
              href="https://vasilvestre.dev/legal"
              className="hover:text-brand-primary-text"
            >
              Privacy
            </a>
          </div>
        </div>
      </footer>
    </div>
  );
}

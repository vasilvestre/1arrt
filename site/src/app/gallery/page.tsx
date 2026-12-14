import Link from "next/link";

export const metadata = {
  title: "Component gallery - onerarrt",
  description:
    "Every shared UI component of onerarrt, rendered live. Built with Rune and compiled to WebAssembly.",
};

export default function GalleryPage() {
  return (
    <div className="flex w-full flex-col">
      <header className="w-full border-b border-neutral-border/60">
        <div className="mx-auto flex max-w-6xl items-center justify-between px-4 py-3">
          <Link href="/" className="text-lg font-semibold text-neutral-text">
            onerarrt
          </Link>
          <nav className="flex items-center gap-5 text-sm text-neutral-text-secondary">
            <Link href="/docs/" className="hover:text-brand-primary-text">
              Docs
            </Link>
            <Link href="/demo/" className="hover:text-brand-primary-text">
              Live demo
            </Link>
            <a
              href="https://github.com/vasilvestre/1arrt"
              className="hover:text-brand-primary-text"
            >
              GitHub
            </a>
          </nav>
        </div>
      </header>
      <p className="mx-auto max-w-6xl px-4 py-4 text-sm text-neutral-text-secondary">
        The gallery is the onerarrt UI itself, compiled with Rune to
        WebAssembly. Every story below runs the same components the app uses.
      </p>
      <iframe
        src="/gallery-app/index.html"
        title="onerarrt component gallery"
        className="min-h-[calc(100vh-9rem)] w-full border-0"
      />
    </div>
  );
}

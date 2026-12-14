# onerarrt showcase site

The public site at `https://onearrt.vasilvestre.dev`: landing page, docs, component
gallery and a live demo.

| Path | What it is |
| --- | --- |
| `/` | Landing page, `src/app/page.tsx` |
| `/docs/*` | Markdown docs from `content/docs/`, rendered by TinaCMS (TinaDocs template) |
| `/gallery/` | The Rune gallery example, compiled to WebAssembly and iframed from `/gallery-app/` |
| `/demo/` | A real onerarrt instance, proxied by Caddy with `url_base = "/demo"` |

## Build

Node 22 or newer and npm.

```bash
npm install
npm run build        # static export into out/
npm run serve        # inspect out/ on http://localhost:3000
```

`npm run build` runs `tinacms build --content=local` and then `next build`. Content is
local: no TinaCloud project is involved, and `.env` holds placeholder credentials that
Tina 3 requires even when it never talks to the cloud. The build fixes its own ports
(9101 for the data layer, 4101 for the GraphQL bridge) so it runs next to another
TinaCMS project without colliding. Visual editing works in `npm run dev` at `/admin`.

## Gallery

The gallery is the `rune` app, not this Next project. Build it into the static folder
before building the site:

```bash
scripts/gallery-web.sh site/public/gallery-app
```

`public/gallery-app/` is generated output and stays out of git. Without it, `/gallery/`
loads an empty frame.

## Publish

```bash
scripts/deploy-site.sh
```

It builds the site and rsyncs `site/out/` to `/srv/onearrt-site` on janus. Caddy serves
that folder. The demo runs on its own port and is deployed by `scripts/deploy-demo.sh`
at the repository root.

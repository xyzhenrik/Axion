# Axion website

Static marketing site for Axion: Astro, TypeScript, vanilla CSS, one tiny script. English at the root, German under `/de/`.
No analytics, no cookies, no third-party requests.

## Develop

```bash
cd web
npm install
npm run dev          # http://localhost:4321
npm run build        # -> dist/
npm run preview      # serve dist/
npm run check        # astro check + build + SEO gate (scripts/check-seo.mjs)
node scripts/check-i18n.mjs   # German dictionary in step with the source
```

Node 22.23+ (CI uses 24). The licenses page reads `LICENSE` and `THIRD_PARTY_LICENSES` from the repository root, so build inside the repository.

## Configuration (src/config.ts)

| Setting | Source | Meaning |
|---|---|---|
| `SITE_URL` | env | Canonical origin, no trailing slash. Placeholder `https://axion.example` until set. |
| `BASE_PATH` | env | `/` or `/repo` (GitHub Pages project site). |
| `OPERATOR` | file | Name, address, email for the imprint. **Empty on purpose: the owner fills them in.** |
| `LATEST_VERSION` | file | Shown on the download page and in JSON-LD. |

Every internal link goes through `href()` / `withBase()`, every absolute URL through `absoluteUrl()`. Try it:

```bash
SITE_URL=https://xyzhenrik.github.io BASE_PATH=/Axion npm run build && node scripts/check-seo.mjs
```

## Deploy (GitHub Pages)

`.github/workflows/web.yml` builds with the origin and base path reported by `actions/configure-pages`, runs the gates, and deploys.
Once: repository Settings > Pages > Source: **GitHub Actions**. Moving to a custom domain needs no code change: set the domain in Pages and re-run.
Redirects and headers (HTTP to HTTPS, caching) are the host's job; GitHub Pages gives you HTTPS and sensible caching.

## Structure

```
src/config.ts        site URL, base path, repo links, operator data
src/routes.ts        every page: EN + DE path, breadcrumb parent, label (drives hreflang, sitemap, llms.txt, nav)
src/meta.ts          title + description per route and language
src/i18n/            tr() helper (English source) and de.json
src/lib/             link helpers, JSON-LD builders
src/styles/          tokens.css (all raw values), base.css, glass.css
src/components/      Seo, GlobalNav, Footer, Article (header + big picture + tile grid), Tile, PlusModal (glass "+" tile modal),
                     GlassTour (segmented crossfade), TileVisual (HTML/CSS mock UIs), Screenshot, GlassPanel, Intro, Button,
                     Table, Faq, Breadcrumbs, SegmentedSwitch, GlassLensDemo
src/layouts/         BaseLayout (head, nav, footer), DocLayout (plain content page)
src/views/           page bodies, shared by the EN and DE route files
src/pages/           route files (thin) + robots.txt, sitemap.xml, llms.txt, og/*.png endpoints
src/scripts/enhance.ts   the only JS: the translation-words animation and the mobile menu (no scroll-driven motion)
scripts/             check-seo.mjs (post-build gate), check-i18n.mjs
```

### Adding a page

1. Add the route to `src/routes.ts` (EN and DE path, parent, label) and its title/description to `src/meta.ts`.
2. Write a view in `src/views/` (use `DocLayout` for text pages), and two thin route files (`src/pages/...`, `src/pages/de/...`).
3. Text goes through `tr("English")`; add the German string to `src/i18n/de.json` (`node scripts/check-i18n.mjs --missing` lists what is missing).
4. `npm run check`. The gate fails on missing title/description/canonical/hreflang/h1, duplicate titles, non-reciprocal hreflang, unparsable JSON-LD, broken internal links, a sitemap that disagrees with the pages.

### Product imagery (real captures)

The screenshots are real `axion --capture` runs of the release binary against the demo pages in `scripts/capture/demo/`:

```bash
web/scripts/capture-screens.sh [--bin PATH] [--monitor DP-3] [--only NAME]   # writes src/assets/screenshots/<name>-<light|dark>.webp
```

Throwaway config/profile/device-key dirs, generated wallpapers, windows unfocused and muted. When the UI redesign lands, rerun it and rebuild: nothing else changes, because pages only name a shot (`<Screenshot name="page" />`).

### Design notes

- Tokens: `src/styles/tokens.css`. Accent is "refraction cyan" (`#006f83` on light, `#5cd9ee` on dark). Fluid type = `clamp()` between 375 and 1440 px. Section themes `.theme-light|grey|dark|accent` flip hard at section edges.
- Dark scheme follows `prefers-color-scheme`; dark sections are always dark.
- Structure follows the reference page: hero, then one repeated `Article` (header, one big picture, 12-column tile grid: 24px gap, 1395px max, 2 columns <= 1068px, 1 column <= 734px), then developers and resources. White tiles on `#fafafa`, 18px radius, no shadow. No sticky chapter nav, no reveal-on-scroll, no scroll scrubbing.
- Motion: the "+" tile modal (CSS only, 0.66s), the segmented glass tour (spring thumb, 0.3/0.4s crossfade), the translation words (WAAPI, once). `prefers-reduced-motion` shows final states; without JS everything is visible; `prefers-contrast` / `prefers-reduced-transparency` make glass solid.
- Product images: only through `<Screenshot name=...>` (light/dark pair, AVIF/WebP/PNG, explicit width/height, per-breakpoint crop via `ratio`/`pos`/`zoom`); without a capture it falls back to a CSS mock tagged "Illustration".
- OG images: generated at build per route and language (`src/pages/og/[name].png.ts`, sharp + SVG template; text uses the build machine's sans-serif).

## Budgets (measured on the current build, gzip)

Home HTML about 10 KB, CSS about 9 KB for the whole site, JS about 2 KB inline, no web fonts (system stack, Inter if installed), no third-party requests.

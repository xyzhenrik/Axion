import type { APIRoute } from 'astro';
import { routes, routeKeys } from '../routes';
import { LANGS, LOCALE } from '../i18n';
import { abs } from '../lib/links';

/**
 * One sitemap with xhtml:link alternates (en, de, x-default -> en) for every route.
 * No lastmod yet: it must be a real content-change date, never the build time (Phase 2: from git / front matter).
 */
export const GET: APIRoute = () => {
  const urls = routeKeys
    .filter((k) => routes[k].indexable)
    .flatMap((k) =>
      LANGS.map((lang) => {
        const alt = LANGS.map((l) => `    <xhtml:link rel="alternate" hreflang="${LOCALE[l].html}" href="${abs(k, l)}"/>`).join('\n');
        return `  <url>\n    <loc>${abs(k, lang)}</loc>\n${alt}\n    <xhtml:link rel="alternate" hreflang="x-default" href="${abs(k, 'en')}"/>\n  </url>`;
      }),
    )
    .join('\n');
  const xml = `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">\n${urls}\n</urlset>\n`;
  return new Response(xml, { headers: { 'Content-Type': 'application/xml; charset=utf-8' } });
};

/**
 * Open Graph images, one per route and language, rendered at build time from an SVG template
 * (dark glass card, logo, page title) with sharp. Phase 2 can swap the template for real captures.
 * Text uses whatever sans-serif the build machine has (librsvg); CI images ship DejaVu/Liberation.
 */
import type { APIRoute, GetStaticPaths } from 'astro';
import sharp from 'sharp';
import { routeKeys } from '../../routes';
import { metaFor } from '../../meta';
import { LANGS, useTr, type Lang } from '../../i18n';

const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

function wrap(text: string, max: number): string[] {
  const words = text.split(/\s+/);
  const lines: string[] = [];
  let cur = '';
  for (const w of words) {
    if ((cur + ' ' + w).trim().length > max && cur) { lines.push(cur); cur = w; }
    else cur = (cur + ' ' + w).trim();
  }
  if (cur) lines.push(cur);
  return lines.slice(0, 3);
}

function svg(title: string, tagline: string): string {
  const lines = wrap(title, 24);
  const size = lines.length > 2 ? 64 : 76;
  const tspans = lines.map((l, i) => `<tspan x="96" dy="${i === 0 ? 0 : size * 1.12}">${esc(l)}</tspan>`).join('');
  return `<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630" viewBox="0 0 1200 630">
  <defs>
    <radialGradient id="a" cx="15%" cy="15%" r="70%"><stop offset="0" stop-color="#1fc2dc"/><stop offset="1" stop-color="#1fc2dc" stop-opacity="0"/></radialGradient>
    <radialGradient id="b" cx="92%" cy="10%" r="60%"><stop offset="0" stop-color="#7c5cff"/><stop offset="1" stop-color="#7c5cff" stop-opacity="0"/></radialGradient>
    <radialGradient id="c" cx="80%" cy="105%" r="65%"><stop offset="0" stop-color="#ff8a4c"/><stop offset="1" stop-color="#ff8a4c" stop-opacity="0"/></radialGradient>
    <linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".26"/><stop offset="1" stop-color="#fff" stop-opacity=".07"/></linearGradient>
  </defs>
  <rect width="1200" height="630" fill="#0f1620"/>
  <rect width="1200" height="630" fill="url(#a)"/><rect width="1200" height="630" fill="url(#b)"/><rect width="1200" height="630" fill="url(#c)"/>
  <rect x="56" y="56" width="1088" height="518" rx="48" fill="url(#g)" stroke="#fff" stroke-opacity=".4" stroke-width="2"/>
  <g fill="#fff" transform="translate(1010 150) scale(2.2) translate(-83 -78.5)"><polygon points="81,34 86,34 135,123 107,123 73,100 59,123 31,123 57,77 90,99 71,56"/></g>
  <text x="96" y="170" font-family="Inter, Helvetica, Arial, sans-serif" font-size="30" font-weight="600" fill="#fff" fill-opacity=".85">Axion</text>
  <text x="96" y="300" font-family="Inter, Helvetica, Arial, sans-serif" font-size="${size}" font-weight="700" fill="#fff" letter-spacing="-1.5">${tspans}</text>
  <text x="96" y="520" font-family="Inter, Helvetica, Arial, sans-serif" font-size="30" fill="#fff" fill-opacity=".8">${esc(tagline)}</text>
</svg>`;
}

export const getStaticPaths = (() => {
  const paths = routeKeys.flatMap((k) =>
    LANGS.map((lang) => ({ params: { name: `${k}-${lang}` }, props: { key: k as string, lang } })),
  );
  paths.push({ params: { name: 'default' }, props: { key: 'home', lang: 'en' as Lang } });
  return paths;
}) satisfies GetStaticPaths;

export const GET: APIRoute = async ({ props }) => {
  const { key, lang } = props as { key: (typeof routeKeys)[number]; lang: Lang };
  const meta = metaFor(key, lang);
  const tr = useTr(lang);
  const title = key === 'home' ? tr("Liquid Glass Browser for Linux") : meta.title;
  const png = await sharp(Buffer.from(svg(title, tr("Free and open source"))), { density: 72 }).png({ compressionLevel: 9, palette: true }).toBuffer();
  return new Response(new Uint8Array(png), { headers: { 'Content-Type': 'image/png' } });
};

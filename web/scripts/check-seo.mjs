#!/usr/bin/env node
/**
 * Post-build gate: `npm run check` (astro check, astro build, this script). Exit code 1 on any error.
 * Reads dist/ only, with no dependencies.
 *
 *  - every page: title, meta description, canonical (absolute, self), exactly one h1, html lang
 *  - hreflang: en + de + x-default, self-referencing, reciprocal, canonical matches the page's own language entry
 *  - JSON-LD parses; @graph has Organization + WebSite; BreadcrumbList on non-home pages; FAQPage questions are visible
 *  - no duplicate titles / descriptions; length warnings
 *  - sitemap lists exactly the indexable pages; robots.txt starts with the logo and points at the sitemap; llms.txt exists
 *  - every internal link / asset resolves inside dist/ and carries the base path
 *  - prints a weight table (HTML / CSS / JS, gzip)
 */
import { readFileSync, readdirSync, statSync, existsSync } from 'node:fs';
import { join, dirname, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const dist = join(root, 'dist');
const SITE_URL = (process.env.SITE_URL?.trim() || 'https://axion.example').replace(/\/+$/, '');
let BASE = (process.env.BASE_PATH ?? '/').trim();
BASE = BASE === '' || BASE === '/' ? '' : '/' + BASE.replace(/^\/+|\/+$/g, '');

const errors = [];
const warnings = [];
const err = (page, msg) => errors.push(`${page}: ${msg}`);
const warn = (page, msg) => warnings.push(`${page}: ${msg}`);

if (!existsSync(dist)) { console.error('dist/ is missing: run `npm run build` first'); process.exit(1); }

function walk(dir) {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
}
const files = walk(dist);
const htmlFiles = files.filter((f) => f.endsWith('.html'));

const attr = (tag, name) => tag.match(new RegExp(`\\b${name}\\s*=\\s*("([^"]*)"|'([^']*)')`, 'i'))?.slice(2).find((v) => v !== undefined);
const decode = (s) => s.replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;|&#x27;/g, "'");
const urlOf = (file) => {
  const rel = relative(dist, file).replace(/\\/g, '/');
  if (rel === '404.html') return null;
  return SITE_URL + BASE + '/' + rel.replace(/index\.html$/, '');
};

const pages = new Map(); // canonical url -> info
for (const file of htmlFiles) {
  const name = '/' + relative(dist, file).replace(/\\/g, '/');
  const html = readFileSync(file, 'utf8');
  const is404 = name === '/404.html';
  const head = html.match(/<head[\s\S]*?<\/head>/i)?.[0] ?? '';

  const title = decode(head.match(/<title>([\s\S]*?)<\/title>/i)?.[1] ?? '').trim();
  if (!title) err(name, 'missing <title>');
  const metas = [...head.matchAll(/<meta\b[^>]*>/gi)].map((m) => m[0]);
  const meta = (n) => metas.find((m) => attr(m, 'name') === n);
  const prop = (n) => metas.find((m) => attr(m, 'property') === n);
  const desc = decode(attr(meta('description') ?? '', 'content') ?? '').trim();
  if (!desc) err(name, 'missing meta description');
  if (desc && (desc.length < 70 || desc.length > 175)) warn(name, `description length ${desc.length} (aim for 70-175)`);
  if (title.length > 65) warn(name, `title length ${title.length} (aim for <= 65)`);

  const links = [...head.matchAll(/<link\b[^>]*>/gi)].map((m) => m[0]);
  const canonicals = links.filter((l) => attr(l, 'rel') === 'canonical').map((l) => attr(l, 'href'));
  const alts = links.filter((l) => attr(l, 'rel') === 'alternate' && attr(l, 'hreflang')).map((l) => [attr(l, 'hreflang'), attr(l, 'href')]);
  const robots = attr(meta('robots') ?? '', 'content') ?? '';
  const lang = attr(html.match(/<html\b[^>]*>/i)?.[0] ?? '', 'lang');
  if (!lang) err(name, 'missing <html lang>');

  const h1s = [...html.matchAll(/<h1\b/gi)].length;
  if (h1s !== 1) err(name, `expected exactly one <h1>, found ${h1s}`);

  if (is404) {
    if (!/noindex/.test(robots)) err(name, '404 page must be noindex');
    if (canonicals.length) err(name, '404 page must have no canonical');
  } else {
    const self = urlOf(file);
    if (canonicals.length !== 1) err(name, `expected one canonical, found ${canonicals.length}`);
    else if (canonicals[0] !== self) err(name, `canonical ${canonicals[0]} != expected ${self}`);
    if (/noindex/.test(robots)) err(name, 'indexable page is noindex');
    const langs = alts.map(([l]) => l).sort().join(',');
    if (langs !== 'de,en,x-default') err(name, `hreflang set is "${langs}", expected de,en,x-default`);
    const own = alts.find(([l]) => l === lang)?.[1];
    if (own !== self) err(name, `hreflang ${lang} (${own}) is not the page itself (${self})`);
    if (alts.find(([l]) => l === 'x-default')?.[1] !== alts.find(([l]) => l === 'en')?.[1]) err(name, 'x-default should point at the English URL');
    pages.set(self, { name, title, desc, alts: Object.fromEntries(alts), lang, html });
  }
  for (const p of ['og:title', 'og:description', 'og:image', 'og:type']) if (!prop(p)) err(name, `missing ${p}`);
  if (!meta('twitter:card') && !metas.some((m) => attr(m, 'name') === 'twitter:card')) err(name, 'missing twitter:card');

  // JSON-LD
  const ld = [...head.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/gi)];
  if (ld.length !== 1) err(name, `expected one JSON-LD block, found ${ld.length}`);
  for (const [, json] of ld) {
    let data;
    try { data = JSON.parse(json); } catch (e) { err(name, `JSON-LD does not parse: ${e.message}`); continue; }
    const nodes = data['@graph'] ?? [data];
    const types = nodes.map((n) => n['@type']);
    for (const t of ['Organization', 'WebSite']) if (!types.includes(t)) err(name, `JSON-LD lacks ${t}`);
    if (!is404 && name !== '/index.html' && name !== '/de/index.html' && !types.includes('BreadcrumbList')) err(name, 'JSON-LD lacks BreadcrumbList');
    const faq = nodes.find((n) => n['@type'] === 'FAQPage');
    if (faq) for (const q of faq.mainEntity) if (!html.includes(q.name.replace(/&/g, '&amp;').replace(/'/g, '&#39;')) && !html.includes(q.name)) warn(name, `FAQ question not found verbatim in the visible page: ${q.name}`);
    const app = nodes.find((n) => n['@type'] === 'SoftwareApplication');
    if (app) {
      if (app.applicationCategory !== 'BrowserApplication') err(name, 'SoftwareApplication.applicationCategory');
      if (!Array.isArray(app.operatingSystem) || app.operatingSystem.join() !== 'Linux') err(name, 'SoftwareApplication.operatingSystem must be [Linux] until other systems ship');
      if (app.offers?.price !== '0') err(name, 'SoftwareApplication offer price must be 0');
    }
    if (nodes.some((n) => 'aggregateRating' in n || 'review' in n)) err(name, 'no ratings/reviews allowed');
  }
}

// duplicates + hreflang reciprocity
const seenTitle = new Map(), seenDesc = new Map();
for (const [url, p] of pages) {
  if (seenTitle.has(p.title)) err(p.name, `duplicate title with ${seenTitle.get(p.title)}`); else seenTitle.set(p.title, p.name);
  if (seenDesc.has(p.desc)) err(p.name, `duplicate description with ${seenDesc.get(p.desc)}`); else seenDesc.set(p.desc, p.name);
  for (const [l, target] of Object.entries(p.alts)) {
    if (l === 'x-default') continue;
    const other = pages.get(target);
    if (!other) { err(p.name, `hreflang ${l} points at ${target}, which is not a built page`); continue; }
    if (other.lang !== l) err(p.name, `hreflang ${l} points at a page whose lang is ${other.lang}`);
    for (const [l2, t2] of Object.entries(other.alts)) if (t2 !== p.alts[l2]) err(p.name, `hreflang not reciprocal: ${l2} is ${p.alts[l2]} here but ${t2} on ${other.name}`);
  }
}

// internal links and assets
const distHas = (pathname) => {
  const p = pathname.startsWith(BASE + '/') || BASE === '' ? pathname.slice(BASE.length) : null;
  if (p === null) return false;
  const clean = decodeURIComponent(p.split('#')[0].split('?')[0]);
  const target = join(dist, clean);
  return (existsSync(target) && statSync(target).isFile()) || existsSync(join(target, 'index.html'));
};
for (const file of htmlFiles) {
  const name = '/' + relative(dist, file).replace(/\\/g, '/');
  const html = readFileSync(file, 'utf8');
  for (const m of html.matchAll(/\b(?:href|src)="([^"]+)"/g)) {
    const u = decode(m[1]);
    if (/^(https?:|mailto:|tel:|data:|#|javascript:)/.test(u)) continue;
    if (!u.startsWith('/')) { err(name, `relative link ${u}`); continue; }
    if (u.startsWith('//')) continue;
    if (!distHas(u)) err(name, `broken internal link ${u}`);
  }
  for (const m of html.matchAll(/<img\b[^>]*>/gi)) if (attr(m[0], 'alt') === undefined) err(name, 'img without alt');
}

// machine files
const robots = existsSync(join(dist, 'robots.txt')) ? readFileSync(join(dist, 'robots.txt'), 'utf8') : '';
const LOGO_FIRST = '#                  ###';
if (!robots.startsWith(LOGO_FIRST)) err('/robots.txt', 'does not start with the ASCII logo');
const commentLines = robots.split('\n').filter((l) => l.startsWith('#'));
if (commentLines.length !== 15) err('/robots.txt', `expected 15 logo comment lines, found ${commentLines.length}`);
if (robots.split('\n').some((l) => l && !l.startsWith('#') && !/^(User-agent|Allow|Disallow|Sitemap):/.test(l))) err('/robots.txt', 'unexpected line');
if (!robots.includes(`Sitemap: ${SITE_URL}${BASE}/sitemap.xml`)) err('/robots.txt', 'Sitemap line wrong');
const sm = existsSync(join(dist, 'sitemap.xml')) ? readFileSync(join(dist, 'sitemap.xml'), 'utf8') : '';
const locs = [...sm.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1]);
for (const l of locs) if (!pages.has(l)) err('/sitemap.xml', `lists ${l}, which is not a built canonical page`);
for (const u of pages.keys()) if (!locs.includes(u)) err('/sitemap.xml', `does not list ${u}`);
if (!existsSync(join(dist, 'llms.txt'))) err('/llms.txt', 'missing');

// weights
const gz = (f) => gzipSync(readFileSync(f), { level: 9 }).length;
const kb = (n) => (n / 1024).toFixed(1).padStart(6) + ' KB';
const css = files.filter((f) => f.endsWith('.css'));
const js = files.filter((f) => f.endsWith('.js'));
console.log('\nweights (gzip)');
console.log(`  CSS total   ${kb(css.reduce((a, f) => a + gz(f), 0))}  (${css.length} file${css.length === 1 ? '' : 's'})`);
console.log(`  JS total    ${kb(js.reduce((a, f) => a + gz(f), 0))}  (${js.length} file${js.length === 1 ? '' : 's'})`);
for (const [url, p] of pages) {
  if (!['/', '/de/', '/download/', '/privacy-policy/'].some((s) => url === SITE_URL + BASE + s)) continue;
  const inlineCss = [...p.html.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)].reduce((a, m) => a + gzipSync(m[1]).length, 0);
  const inlineJs = [...p.html.matchAll(/<script(?![^>]*ld\+json)[^>]*>([\s\S]*?)<\/script>/g)].reduce((a, m) => a + gzipSync(m[1]).length, 0);
  console.log(`  ${p.name.padEnd(28)} inline JS ${kb(inlineJs).trim()}, HTML ${kb(gz(join(dist, p.name.slice(1))))}  (inline CSS ${kb(inlineCss).trim()})`);
}

const imprint = readFileSync(join(root, 'src', 'config.ts'), 'utf8');
if (/name:\s*'',/.test(imprint)) console.log('\nnote: OPERATOR in src/config.ts is empty, so the imprint shows placeholders (owner to fill in before launch)');
if (SITE_URL === 'https://axion.example') console.log('note: SITE_URL is the placeholder https://axion.example (set SITE_URL / BASE_PATH for the real deploy)');

for (const w of warnings) console.warn(`warn  ${w}`);
for (const e of errors) console.error(`ERROR ${e}`);
console.log(`\n${pages.size} pages checked, ${errors.length} error(s), ${warnings.length} warning(s)`);
process.exit(errors.length ? 1 : 0);

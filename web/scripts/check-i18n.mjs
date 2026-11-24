#!/usr/bin/env node
/**
 * Keeps src/i18n/de.json in step with the source: every tr("...") literal needs a German entry,
 * and entries nothing uses any more are reported. `--missing` prints the missing keys as JSON.
 */
import { readFileSync, writeFileSync, readdirSync, statSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const src = join(root, 'src');

function walk(dir) {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? walk(p) : /\.(astro|ts)$/.test(n) ? [p] : [];
  });
}

const re = /\btr\(\s*(["'`])((?:\\.|(?!\1)[^\\])*)\1\s*,?\s*\)/g;
const used = new Map();
for (const file of walk(src)) {
  const text = readFileSync(file, 'utf8');
  for (const m of text.matchAll(re)) {
    if (m[1] === '`' && m[2].includes('${')) {
      console.error(`${file}: tr() with an interpolated template literal: ${m[2]}`);
      process.exitCode = 1;
      continue;
    }
    const key = m[2].replace(/\\(["'`\\])/g, '$1');
    used.set(key, file);
  }
  // route labels are translated at use (tr(routes[k].label)), so they are collected from the registry
  if (file.endsWith('routes.ts')) {
    for (const m of text.matchAll(/\blabel:\s*'([^']*)'/g)) used.set(m[1], file);
  }
}

const de = JSON.parse(readFileSync(join(src, 'i18n', 'de.json'), 'utf8'));
const missing = [...used.keys()].filter((k) => !(k in de));
const unused = Object.keys(de).filter((k) => !used.has(k));

if (process.argv.includes('--prune')) {
  const kept = Object.fromEntries(Object.entries(de).filter(([k]) => used.has(k)));
  writeFileSync(join(src, 'i18n', 'de.json'), JSON.stringify(kept, null, 2) + '\n');
  console.log(`pruned ${unused.length} unused entr${unused.length === 1 ? 'y' : 'ies'}`);
  process.exit(0);
}
if (process.argv.includes('--missing')) {
  console.log(JSON.stringify(Object.fromEntries(missing.map((k) => [k, ''])), null, 2));
  process.exit(0);
}
if (missing.length) {
  console.error(`i18n: ${missing.length} string(s) without German translation:`);
  missing.forEach((k) => console.error(`  - ${JSON.stringify(k)}  (${used.get(k).replace(root + '/', '')})`));
  process.exitCode = 1;
}
const empty = Object.entries(de).filter(([, v]) => !String(v).trim());
if (empty.length) {
  console.error(`i18n: ${empty.length} empty German translation(s)`);
  process.exitCode = 1;
}
if (unused.length) {
  console.error(`i18n: ${unused.length} unused German entr${unused.length === 1 ? 'y' : 'ies'}:`);
  unused.forEach((k) => console.error(`  - ${JSON.stringify(k)}`));
  process.exitCode = 1;
}
if (!process.exitCode) console.log(`i18n ok: ${used.size} strings translated`);

#!/usr/bin/env node
/**
 * Generates the demo wallpapers used by capture-screens.sh (start page backgrounds).
 * Usage: node wallpapers.mjs OUT_DIR
 * Own artwork: soft colour fields in the site's palette, no stock photos.
 */
import sharp from 'sharp';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';

const out = process.argv[2];
if (!out) { console.error('usage: wallpapers.mjs OUT_DIR'); process.exit(1); }
mkdirSync(out, { recursive: true });

const W = 2560, H = 1600;
const sets = {
  aurora: { base: '#0b2233', blobs: [['#1fc2dc', 0.18, 0.2, 0.55], ['#7c5cff', 0.85, 0.15, 0.5], ['#ff8a4c', 0.7, 1.0, 0.6], ['#34d399', 0.1, 0.95, 0.35]] },
  dusk: { base: '#1b1340', blobs: [['#ff8a4c', 0.2, 0.9, 0.6], ['#e8503a', 0.8, 0.8, 0.5], ['#7c5cff', 0.5, 0.1, 0.6], ['#5cd9ee', 0.95, 0.1, 0.3]] },
  mist: { base: '#dfe9f3', blobs: [['#9fe6f3', 0.15, 0.15, 0.55], ['#c7b8ff', 0.85, 0.2, 0.5], ['#ffd3b0', 0.75, 0.95, 0.55], ['#b7f0d8', 0.1, 0.9, 0.4]] },
};

for (const [name, s] of Object.entries(sets)) {
  const defs = s.blobs.map(([c, x, y, r], i) =>
    `<radialGradient id="g${i}" cx="${x}" cy="${y}" r="${r}"><stop offset="0" stop-color="${c}" stop-opacity="0.95"/><stop offset="1" stop-color="${c}" stop-opacity="0"/></radialGradient>`).join('');
  const rects = s.blobs.map((_, i) => `<rect width="${W}" height="${H}" fill="url(#g${i})"/>`).join('');
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}"><defs>${defs}</defs><rect width="${W}" height="${H}" fill="${s.base}"/>${rects}</svg>`;
  await sharp(Buffer.from(svg)).jpeg({ quality: 90 }).toFile(join(out, `${name}.jpg`));
  console.log('wrote', join(out, `${name}.jpg`));
}

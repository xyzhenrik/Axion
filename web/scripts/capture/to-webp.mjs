#!/usr/bin/env node
/** Converts the captured PNGs to high-quality WebP (the site's source images). Usage: to-webp.mjs IN_DIR OUT_DIR */
import sharp from 'sharp';
import { readdirSync, mkdirSync } from 'node:fs';
import { join, basename } from 'node:path';

const [, , input, output] = process.argv;
if (!input || !output) { console.error('usage: to-webp.mjs IN_DIR OUT_DIR'); process.exit(1); }
mkdirSync(output, { recursive: true });
for (const f of readdirSync(input).filter((n) => n.endsWith('.png'))) {
  const dest = join(output, basename(f, '.png') + '.webp');
  await sharp(join(input, f)).webp({ quality: 92, effort: 5 }).toFile(dest);
  console.log('wrote', dest);
}

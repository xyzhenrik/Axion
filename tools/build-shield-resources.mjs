#!/usr/bin/env node
// Builds crates/axion-shields/resources/resources.json: uBlock Origin's redirect resources
// (web_accessible_resources) and scriptlets, in adblock-rust's `Resource` JSON format.
//
// Usage: node tools/build-shield-resources.mjs [UBO_CHECKOUT_DIR]
//   Without an argument it clones the pinned uBlock Origin tag below into a temp directory
//   (needs git and network). With an argument it uses that checkout as it is.
// Refresh: bump UBO_TAG (and UBO_COMMIT), run this, commit resources.json + resources.version.
//
// Scriptlets: uBO registers them as functions (`registerScriptlet(fn, {name, aliases,
// dependencies})`). adblock-rust's "function style" resources take exactly that: the function's
// source as `application/javascript` (named `x.js`) and helper functions as `fn/javascript`
// (named `x.fn`), with the dependency names listed. Trusted-only scriptlets and the ones that
// run in the isolated world are left out: filter lists cannot use them in a page anyway.

import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const UBO_TAG = '1.77.4';
const UBO_COMMIT = '107ff911f2c091fb38ef9b3d3c7e84e2d0eb18fa';

const here = dirname(fileURLToPath(import.meta.url));
const outDir = join(here, '..', 'crates', 'axion-shields', 'resources');

let ubo = process.argv[2];
if (!ubo) {
    ubo = join(mkdtempSync(join(tmpdir(), 'ubo-')), 'ubo');
    execFileSync('git', ['clone', '-q', '--depth', '1', '--branch', UBO_TAG,
        'https://github.com/gorhill/uBlock', ubo], { stdio: 'inherit' });
    const head = execFileSync('git', ['-C', ubo, 'rev-parse', 'HEAD']).toString().trim();
    if (head !== UBO_COMMIT) throw new Error(`tag ${UBO_TAG} is ${head}, expected ${UBO_COMMIT}`);
}

const mimeOf = name => {
    const ext = name.includes('.') ? name.slice(name.lastIndexOf('.') + 1) : '';
    return ({
        css: 'text/css', gif: 'image/gif', html: 'text/html', js: 'application/javascript',
        json: 'application/json', mp3: 'audio/mp3', mp4: 'video/mp4', png: 'image/png',
        txt: 'text/plain', xml: 'text/xml',
    })[ext] ?? 'text/plain'; // `empty`
};
const b64 = data => Buffer.from(data).toString('base64');
const out = [];

// Redirect resources.
const { default: redirects } = await import(pathToFileURL(join(ubo, 'src/js/redirect-resources.js')));
const warDir = join(ubo, 'src/web_accessible_resources');
for (const [name, props] of redirects) {
    if (props.requiresTrust || props.params) continue; // click2load.html and friends
    const file = join(warDir, name);
    if (!existsSync(file)) throw new Error(`missing ${file}`);
    const alias = props.alias === undefined ? [] : [].concat(props.alias);
    out.push({ name, aliases: alias, kind: { mime: mimeOf(name) }, content: b64(readFileSync(file)) });
}
const redirectCount = out.length;

// Scriptlets.
const { builtinScriptlets } = await import(pathToFileURL(join(ubo, 'src/js/resources/scriptlets.js')));
let skipped = 0;
for (const s of builtinScriptlets) {
    const isFn = s.name.endsWith('.fn');
    if (s.requiresTrust || s.world === 'ISOLATED' || typeof s.fn !== 'function') { skipped++; continue; }
    const source = s.fn.toString();
    // Helpers are only pasted in (a `class` is fine); injectable scriptlets are called by name.
    if (!isFn && !/^function\s+[^\s(){}]+\s*\(/.test(source)) throw new Error(`unsupported source for ${s.name}`);
    const entry = {
        name: s.name,
        aliases: s.aliases ?? [],
        kind: { mime: isFn ? 'fn/javascript' : 'application/javascript' },
        content: b64(source),
    };
    if (s.dependencies?.length) entry.dependencies = s.dependencies;
    out.push(entry);
}
// A scriptlet that depends on one of the skipped ones would never work: drop it.
for (let changed = true; changed;) {
    changed = false;
    const names = new Set(out.map(r => r.name));
    for (let i = out.length - 1; i >= 0; i--) {
        if (out[i].dependencies?.some(d => !names.has(d))) { out.splice(i, 1); changed = true; skipped++; }
    }
}

writeFileSync(join(outDir, 'resources.json'), JSON.stringify(out));
writeFileSync(join(outDir, 'resources.version'), `uBlock Origin ${UBO_TAG}\n`);
console.log(`${redirectCount} redirect resources, ${out.length - redirectCount} scriptlet resources (${skipped} skipped)`);

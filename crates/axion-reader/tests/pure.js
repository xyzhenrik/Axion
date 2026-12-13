// The Reader script's pure helpers (CSS variable mapping, reading time, text direction,
// progress), run by Node: `node pure.js path/to/reader.js`.
const fs = require("fs");
const assert = require("assert");

globalThis.__axionReaderTest = {};
const source = fs
  .readFileSync(process.argv[2], "utf8")
  .replace("__AXION_MIN_CHARS__", "600")
  .replace("__AXION_DELAY__", "700");
(0, eval)(source);
const t = globalThis.__axionReaderTest;
assert.ok(t.cssVars, "the script exports its helpers in test mode");

// CSS variable mapping.
let v = t.cssVars({ font: "mono", size: 24, lineHeight: 1.8, width: 840, theme: "sepia" });
assert.strictEqual(v["--axr-size"], "24px");
assert.strictEqual(v["--axr-lh"], "1.8");
assert.strictEqual(v["--axr-width"], "840px");
assert.strictEqual(v["--axr-bg"], "#f4ecd8");
assert.strictEqual(v["--axr-font"], t.FONTS.mono);
assert.strictEqual(v["color-scheme"], "light");
for (const theme of ["light", "sepia", "gray", "dark", "black"]) {
  const vars = t.cssVars({ theme });
  assert.strictEqual(vars["--axr-bg"], t.THEMES[theme].bg, theme);
}
assert.strictEqual(t.cssVars({ theme: "gray" })["color-scheme"], "dark");
assert.strictEqual(t.cssVars({ theme: "black" })["--axr-bg"], "#000000");
for (const font of ["system", "serif", "sans", "mono"]) assert.ok(t.FONTS[font], font);
// Limits: nonsense falls back or clamps.
v = t.cssVars({ size: 1e9, lineHeight: -3, width: NaN, theme: "nope", font: "nope" });
assert.strictEqual(v["--axr-size"], "96px");
assert.strictEqual(v["--axr-lh"], "1");
assert.strictEqual(v["--axr-width"], "680px");
assert.strictEqual(v["--axr-bg"], "#ffffff");
assert.strictEqual(v["--axr-font"], t.FONTS.serif);
assert.strictEqual(t.cssVars()["--axr-size"], "20px");

// Reading time (the same cases as `reading_minutes` in lib.rs).
const words = (n) => Array(n).fill("word").join(" ");
assert.strictEqual(t.readMinutes("", 230, 480), 1);
assert.strictEqual(t.readMinutes("one two three", 230, 480), 1);
assert.strictEqual(t.readMinutes(words(230), 230, 480), 1);
assert.strictEqual(t.readMinutes(words(231), 230, 480), 2);
assert.strictEqual(t.readMinutes(words(920), 230, 480), 4);
assert.strictEqual(t.readMinutes("日".repeat(960), 230, 480), 2);
assert.strictEqual(t.readMinutes("... --- !!!", 230, 480), 1);
assert.strictEqual(t.readMinutes(words(230) + " " + "日".repeat(480), 230, 480), 2);

// Direction.
assert.strictEqual(t.direction("rtl", "en", ""), "rtl");
assert.strictEqual(t.direction("", "ar-EG", "hello"), "rtl");
assert.strictEqual(t.direction("", "he", ""), "rtl");
assert.strictEqual(t.direction("", "en", "plain english text"), "ltr");
assert.strictEqual(t.direction("", "", "مرحبا بالعالم هذا نص عربي"), "rtl");
assert.strictEqual(t.direction("", "", "שלום עולם זה טקסט"), "rtl");
assert.strictEqual(t.direction("ltr", "ar", "مرحبا"), "ltr");
assert.strictEqual(t.direction("", "", ""), "ltr");

// Progress.
assert.strictEqual(t.progress(0, 3000, 1000), 0);
assert.strictEqual(t.progress(1000, 3000, 1000), 0.5);
assert.strictEqual(t.progress(2000, 3000, 1000), 1);
assert.strictEqual(t.progress(9999, 3000, 1000), 1);
assert.strictEqual(t.progress(-5, 3000, 1000), 0);
assert.strictEqual(t.progress(0, 500, 1000), 1);
console.log("reader pure helpers ok");

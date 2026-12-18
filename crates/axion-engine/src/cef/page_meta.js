// Reports the page's icon links (with their media queries) and theme colours to the engine,
// once the document is parsed and whenever they change (pages like GitHub swap their icon
// when the colour scheme changes). Injected into top-level documents only.
// Format (one console message): MARKER, then lines "i\t<url>\t<media>\t<sizes>\t<type>" and
// "c\t<r>,<g>,<b>\t<media>", and always "d\t1" (the page paints a dark background of its own:
// its own dark theme) or "d\t0".
(() => {
  if (window.top !== window || window.__axionMeta) return;
  window.__axionMeta = true;
  const MARKER = "\u0001axion-meta:";
  const clean = (s) => String(s || "").replace(/[\t\n\r]/g, " ").trim();
  const ctx = document.createElement("canvas").getContext("2d");
  const rgb = (value) => {
    if (!ctx || !value) return null;
    ctx.fillStyle = "#010203";
    ctx.fillStyle = value;
    const c = ctx.fillStyle;
    if (c === "#010203" && value.trim().toLowerCase() !== "#010203") return null;
    let m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(c);
    if (m) return [m[1], m[2], m[3]].map((h) => parseInt(h, 16)).join(",");
    m = /^rgba?\((\d+),\s*(\d+),\s*(\d+)(?:,\s*([\d.]+))?\)$/.exec(c);
    if (m && (m[4] === undefined || parseFloat(m[4]) > 0.5)) return [m[1], m[2], m[3]].join(",");
    return null;
  };
  // Whether the page itself is dark (its own dark theme). Computed styles do not include
  // Blink's force dark filter, so they show the page's own look. Two signals, cheapest first:
  // the document declares `color-scheme: dark` (and the browser prefers dark), else most of nine
  // viewport points paint a dark background: the first opaque background of the elements at the
  // point, topmost first (Discord paints its dark theme on deep app containers, not on html or
  // body, and only after load).
  const DARK_LUMA = 0.35;
  const luma = (m) => (0.2126 * +m[1] + 0.7152 * +m[2] + 0.0722 * +m[3]) / 255;
  const RGBA = /^rgba?\((\d+),\s*(\d+),\s*(\d+)(?:,\s*([\d.]+))?\)$/;
  const declaredDark = () => {
    try {
      const scheme = (getComputedStyle(document.documentElement).colorScheme || "").toLowerCase().split(/\s+/);
      if (!scheme.includes("dark")) return false;
      // "dark" alone is dark; "light dark" follows the preference.
      return !scheme.includes("light") || matchMedia("(prefers-color-scheme: dark)").matches;
    } catch (_) {
      return false;
    }
  };
  // 1: dark, 0: light, -1: unknown (an image or gradient paints there).
  const pointDark = (x, y) => {
    const stack = document.elementsFromPoint(x, y);
    const root = document.documentElement;
    if (root && !stack.includes(root)) stack.push(root);
    for (const e of stack) {
      const style = getComputedStyle(e);
      const m = RGBA.exec(style.backgroundColor);
      if (m && (m[4] === undefined || parseFloat(m[4]) >= 0.9)) return luma(m) < DARK_LUMA ? 1 : 0;
      if (style.backgroundImage && style.backgroundImage !== "none") return -1;
    }
    // Nothing paints: the canvas, white.
    return 0;
  };
  const sampledDark = () => {
    const w = innerWidth, h = innerHeight;
    if (!w || !h) return false;
    let dark = 0, light = 0;
    for (const fy of [0.15, 0.5, 0.85]) {
      for (const fx of [0.15, 0.5, 0.85]) {
        const d = pointDark(Math.floor(w * fx), Math.floor(h * fy));
        if (d > 0) dark++;
        else if (d === 0) light++;
      }
    }
    // Images and gradients abstain; the rest decides.
    return dark > light;
  };
  // Once found dark, a document stays dark while it settles (a single-page app's renders must
  // not flip it back and forth: no forced-dark flicker loops). Later, an explicit theme switch
  // (class/style/data-theme on html or body) may turn it light again.
  const STARTED = performance.now();
  const SETTLE_MS = 10000;
  const MIN_GAP_MS = 250;
  let latched = false;
  let sampledAt = -MIN_GAP_MS;
  const ownDark = () => {
    const now = performance.now();
    if (latched && now - STARTED < SETTLE_MS) return true;
    // Churning pages (style tags coming and going) must not be sampled on every change.
    if (now - sampledAt < MIN_GAP_MS) return latched;
    sampledAt = now;
    try {
      latched = declaredDark() || sampledDark();
    } catch (_) {}
    return latched;
  };
  let last = "";
  const report = () => {
    const lines = [];
    for (const link of document.querySelectorAll("link[rel][href]")) {
      const rel = (link.getAttribute("rel") || "").toLowerCase().split(/\s+/);
      if (!rel.includes("icon") && !rel.includes("apple-touch-icon")) continue;
      lines.push(["i", clean(link.href), clean(link.media), clean(link.getAttribute("sizes")), clean(link.getAttribute("type"))].join("\t"));
    }
    for (const meta of document.querySelectorAll('meta[name="theme-color" i][content]')) {
      const c = rgb(meta.getAttribute("content"));
      if (c) lines.push(["c", c, clean(meta.media)].join("\t"));
    }
    lines.push("d\t" + (ownDark() ? "1" : "0"));
    const text = lines.join("\n");
    if (text === last) return;
    last = text;
    console.debug(MARKER + text);
  };
  let pending = 0;
  const soon = () => {
    if (!pending) pending = setTimeout(() => { pending = 0; report(); }, 120);
  };
  // Layout-driven checks (a single-page app mounting its UI) only matter while the page settles.
  const settling = () => {
    if (performance.now() - STARTED < SETTLE_MS) soon();
  };
  const watch = () => {
    report();
    // Single-page apps (Discord) set their theme after the first paint.
    for (const ms of [400, 1500, 4000, 8000]) setTimeout(report, ms);
    addEventListener("load", soon, { once: true });
    for (const node of [document.documentElement, document.body]) {
      if (node) new MutationObserver(soon).observe(node, { attributes: true, attributeFilter: ["class", "style", "data-theme"] });
    }
    // The app's root arrives as a child of the body, and its first layout resizes the document.
    if (document.body) new MutationObserver(settling).observe(document.body, { childList: true });
    try {
      new ResizeObserver(settling).observe(document.documentElement);
    } catch (_) {}
    if (document.head) {
      new MutationObserver(soon).observe(document.head, {
        childList: true, subtree: true, attributes: true,
        attributeFilter: ["href", "rel", "media", "content", "sizes"],
      });
    }
    try {
      matchMedia("(prefers-color-scheme: dark)").addEventListener("change", soon);
    } catch (_) {}
  };
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", watch, { once: true });
  } else {
    watch();
  }
})();

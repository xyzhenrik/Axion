import Foundation

/// The failure reporter of Shields. WebKit says nothing about what a content blocker blocked, so
/// the page reports what failed to load and the core keeps the requests its lists would block (a
/// lower bound: see `docs-parity.md`). It runs in an isolated content world (invisible to the
/// page's scripts), in every frame. It listens (capture phase, so non-bubbling resource errors
/// arrive) for `error` events of `img`, `script`, `link`, `video`, `audio`, `source`, `track`,
/// `embed` and `object` elements, and looks at the `src` of `iframe`s when the document has
/// loaded (a blocked frame fires no error event, so these are candidates the matcher confirms).
/// Requests made from script are handled by `ShieldsRequestScript` (asked before they are made),
/// cross-origin script, image and frame addresses by `ShieldsStatsScript`; the counter counts
/// every address once.
public enum ShieldsScripts {
    public static let handler = ShieldsStatsScript.handler

    /// The reporter (isolated world, all frames, document start).
    public static func reporter() -> String {
        #"""
        (() => {
          if (window.__axionShields) { return; }
          window.__axionShields = true;
          const sent = new Set();
          const pending = new Map();
          let timer = null;
          const flush = () => {
            timer = null;
            if (pending.size === 0) { return; }
            const rows = [];
            pending.forEach((kind, url) => rows.push([url, kind]));
            pending.clear();
            try { window.webkit.messageHandlers.axionShields.postMessage({failed: rows}); } catch (e) {}
          };
          const report = (raw, kind) => {
            try {
              const url = new URL(raw, document.baseURI).href;
              if (!/^https?:/i.test(url) || sent.has(url) || sent.size > 2000) { return; }
              sent.add(url);
              pending.set(url, kind);
              if (!timer) { timer = setTimeout(flush, 400); }
            } catch (e) {}
          };
          const kindOf = (el) => {
            switch (el.tagName) {
              case 'IMG': return 'image';
              case 'SCRIPT': return 'script';
              case 'LINK': return /stylesheet/i.test(el.rel) ? 'stylesheet' : 'other';
              case 'VIDEO': case 'AUDIO': case 'SOURCE': case 'TRACK': return 'media';
              case 'EMBED': case 'OBJECT': return 'object';
              case 'IFRAME': case 'FRAME': return 'subdocument';
              default: return 'other';
            }
          };
          window.addEventListener('error', (event) => {
            const el = event.target;
            if (!el || el === window || !el.tagName) { return; }
            const url = el.currentSrc || el.src || el.href || el.data;
            if (url) { report(url, kindOf(el)); }
          }, true);
          window.addEventListener('load', () => {
            document.querySelectorAll('iframe[src], frame[src]').forEach((f) => report(f.src, 'subdocument'));
          });
        })();
        """#
    }
}

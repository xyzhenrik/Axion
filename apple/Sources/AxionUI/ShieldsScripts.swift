import Foundation

/// The page scripts of Shields. WebKit says nothing about what a content blocker blocked, so the
/// page reports what failed to load and the core keeps the requests its lists would block (a
/// lower bound: see `docs-parity.md`).
///
/// - The *reporter* runs in an isolated content world (invisible to the page's scripts), in every
///   frame. It listens (capture phase, so non-bubbling resource errors arrive) for `error` events
///   of `img`, `script`, `link`, `video`, `audio`, `source`, `track`, `embed` and `object`
///   elements, looks at the `src` of `iframe`s when the document has loaded (a blocked frame fires
///   no error event, so these are candidates the matcher confirms), and gets failures of `fetch`,
///   `XMLHttpRequest`, `sendBeacon` and `WebSocket` from the *page-world helper*.
/// - The *page-world helper* wraps those four APIs to notice a network failure and hands the
///   address to the reporter in a DOM event named by a random token (so a page's own events
///   cannot stand in for it by accident). The wrappers return what the original returns.
enum ShieldsScripts {
    static let handler = "axionShields"

    /// The reporter (isolated world, all frames, document start).
    static func reporter(token: String) -> String {
        """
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
            try { window.webkit.messageHandlers.\(handler).postMessage({failed: rows}); } catch (e) {}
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
          window.addEventListener('\(token)', (event) => {
            try {
              const row = JSON.parse(event.detail);
              if (Array.isArray(row) && row.length === 2) { report(String(row[0]), String(row[1])); }
            } catch (e) {}
          });
          window.addEventListener('load', () => {
            document.querySelectorAll('iframe[src], frame[src]').forEach((f) => report(f.src, 'subdocument'));
          });
        })();
        """
    }

    /// The page-world helper (main world, all frames, document start).
    static func pageHelper(token: String) -> String {
        """
        (() => {
          if (window.__axionShieldsHook) { return; }
          try { Object.defineProperty(window, '__axionShieldsHook', {value: true}); } catch (e) { return; }
          const tell = (url, kind) => {
            try {
              window.dispatchEvent(new CustomEvent('\(token)', {detail: JSON.stringify([String(url), kind])}));
            } catch (e) {}
          };
          const addressOf = (input) => {
            try { return typeof input === 'string' ? input : (input && input.url) || String(input); }
            catch (e) { return ''; }
          };
          if (typeof window.fetch === 'function') {
            const original = window.fetch;
            window.fetch = function (input, init) {
              const result = original.apply(this, arguments);
              try { result.catch(() => tell(addressOf(input), 'xmlhttprequest')); } catch (e) {}
              return result;
            };
          }
          if (window.XMLHttpRequest) {
            const open = XMLHttpRequest.prototype.open;
            XMLHttpRequest.prototype.open = function (method, url) {
              try {
                const address = String(url);
                this.addEventListener('error', () => tell(address, 'xmlhttprequest'));
              } catch (e) {}
              return open.apply(this, arguments);
            };
          }
          if (navigator.sendBeacon) {
            const beacon = navigator.sendBeacon;
            navigator.sendBeacon = function (url) {
              const ok = beacon.apply(this, arguments);
              if (!ok) { tell(url, 'ping'); }
              return ok;
            };
          }
          if (window.WebSocket) {
            const Original = window.WebSocket;
            const Wrapped = function (url, protocols) {
              const socket = protocols === undefined ? new Original(url) : new Original(url, protocols);
              try { socket.addEventListener('error', () => tell(String(url).replace(/^ws/i, 'http'), 'websocket')); } catch (e) {}
              return socket;
            };
            Wrapped.prototype = Original.prototype;
            ['CONNECTING', 'OPEN', 'CLOSING', 'CLOSED'].forEach((k) => { Wrapped[k] = Original[k]; });
            window.WebSocket = Wrapped;
          }
        })();
        """
    }
}

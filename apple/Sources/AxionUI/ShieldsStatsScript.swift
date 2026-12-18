import Foundation

/// The stats script (after Brave's `TrackingProtectionStats.js`): runs in the isolated world of
/// every frame and reports the cross-origin `script`, `img` and `iframe` addresses of the page, at
/// load and as the document changes (MutationObserver), batched every 500 ms. The core re-checks
/// each address with the filter engine and counts those it would block; WebKit's content blocker
/// reports nothing itself, so this is what the page's counter and the privacy card are made of
/// (together with `ShieldsRequestScript` for requests made from script).
public enum ShieldsStatsScript {
    public static let handler = "axionShields"
    /// How long reports are collected before one message is sent.
    public static let batchMilliseconds = 500

    public static func source() -> String {
        #"""
        (() => {
          if (window.__axionStats) { return; }
          const handler = window.webkit && window.webkit.messageHandlers
            && window.webkit.messageHandlers.\#(handler);
          if (!handler) { return; }
          window.__axionStats = true;
          const KINDS = {SCRIPT: 'script', IMG: 'image', IFRAME: 'subdocument', FRAME: 'subdocument'};
          const sent = new Set();
          let pending = [];
          let timer = null;
          const flush = () => {
            timer = null;
            if (pending.length === 0) { return; }
            const rows = pending;
            pending = [];
            try { handler.postMessage({stats: {frame: location.href, rows: rows}}); } catch (e) {}
          };
          const consider = (el) => {
            const kind = KINDS[el.tagName];
            if (!kind) { return; }
            const raw = el.getAttribute && el.getAttribute('src');
            if (!raw) { return; }
            let u;
            try { u = new URL(raw, document.baseURI); } catch (e) { return; }
            if (!/^https?:$/.test(u.protocol) || u.host === location.host) { return; }
            const href = u.href;
            if (sent.has(href) || sent.size > 3000) { return; }
            sent.add(href);
            pending.push([href, kind]);
            if (!timer) { timer = setTimeout(flush, \#(batchMilliseconds)); }
          };
          const scan = (node) => {
            if (!node || node.nodeType !== 1) { return; }
            consider(node);
            if (node.querySelectorAll) {
              node.querySelectorAll('script[src], img[src], iframe[src], frame[src]').forEach(consider);
            }
          };
          scan(document.documentElement);
          document.addEventListener('DOMContentLoaded', () => scan(document.documentElement));
          if (window.MutationObserver) {
            new MutationObserver((records) => {
              for (const record of records) {
                if (record.type === 'attributes') { consider(record.target); }
                else { record.addedNodes.forEach(scan); }
              }
            }).observe(document, {childList: true, subtree: true, attributes: true, attributeFilter: ['src']});
          }
        })();
        """#
    }
}

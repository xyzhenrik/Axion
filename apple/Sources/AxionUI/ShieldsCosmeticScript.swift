import Foundation

/// The cosmetic filtering script (after Brave's): runs in the isolated world of every frame, asks
/// the core for the frame's resources (`ShieldsPageSession.handleFrame`, a reply handler) and then
///
/// - hides the frame's selectors with one constructed stylesheet (`display: none !important`, one
///   rule per selector so an invalid selector only drops itself; a `<style>` element where
///   `adoptedStyleSheets` is missing),
/// - runs the procedural filters (`:has-text()`, `:upward()`, `:matches-css()`, `:xpath()`, ...
///   with their `:remove()`, `:style()`, `:remove-attr()`, `:remove-class()` actions),
/// - hides generically, lazily: the classes and ids the page uses are collected as it changes
///   (MutationObserver, throttled to 100 ms), the core says which generic selectors matter for
///   exactly those, and above 1000 added nodes the observer gives way to polling every second
///   (skipped while the page is hidden, and done at once when it is shown again).
///
/// What the core says is what runs: levels, `shields.hide_ad_elements`, `$generichide` and the
/// Aggressive level's ignoring of it are decided there.
public enum ShieldsCosmeticScript {
    public static let handler = "axionShieldsFrame"
    /// Collected classes and ids are sent at most this often.
    public static let throttleMilliseconds = 100
    /// More added nodes than this and the script polls instead of observing.
    public static let observerNodeLimit = 1000
    public static let pollMilliseconds = 1000

    public static func source() -> String {
        #"""
        (() => {
          if (window.__axionCosmetic) { return; }
          const handler = window.webkit && window.webkit.messageHandlers
            && window.webkit.messageHandlers.\#(handler);
          if (!handler || !/^https?:$/.test(location.protocol)) { return; }
          window.__axionCosmetic = true;

          // ---- hiding
          let sheet = null;
          let styleElement = null;
          const applied = new Set();
          let backlog = [];
          const ensureSheet = () => {
            if (sheet || styleElement) { return true; }
            try {
              if ('adoptedStyleSheets' in document && typeof CSSStyleSheet === 'function') {
                const fresh = new CSSStyleSheet();
                document.adoptedStyleSheets = [...document.adoptedStyleSheets, fresh];
                sheet = fresh;
                return true;
              }
            } catch (e) { sheet = null; }
            const root = document.head || document.documentElement;
            if (!root) { return false; }
            styleElement = document.createElement('style');
            root.appendChild(styleElement);
            return true;
          };
          const hideSelectors = (selectors) => {
            const wanted = backlog.concat(selectors).filter((s) => typeof s === 'string' && s && !applied.has(s));
            backlog = [];
            if (wanted.length === 0) { return; }
            if (!ensureSheet()) { backlog = wanted; return; }
            for (const selector of wanted) {
              applied.add(selector);
              const rule = selector + '{display:none!important}';
              if (sheet) { try { sheet.insertRule(rule, sheet.cssRules.length); } catch (e) {} }
              else { styleElement.appendChild(document.createTextNode(rule + '\n')); }
            }
          };

          // ---- procedural filters
          let procedural = [];
          const handled = new WeakMap();
          const matcher = (arg) => {
            const m = /^\/(.+)\/([gimsuy]*)$/.exec(arg);
            if (m) {
              try {
                const re = new RegExp(m[1], m[2].replace(/[gy]/g, ''));
                return (text) => re.test(text);
              } catch (e) { return () => false; }
            }
            if (arg.indexOf('*') >= 0) {
              const re = new RegExp('^' + arg.split('*').map((p) => p.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('.*') + '$');
              return (text) => re.test(text);
            }
            return (text) => text.indexOf(arg) >= 0;
          };
          const evaluate = (ops) => {
            let nodes = null;
            for (const op of ops) {
              const arg = op.arg === undefined ? '' : String(op.arg);
              if (nodes === null && op.type !== 'css-selector' && op.type !== 'xpath' && op.type !== 'matches-path') {
                nodes = Array.from(document.querySelectorAll('*'));
              }
              switch (op.type) {
                case 'css-selector':
                  if (nodes === null) { nodes = Array.from(document.querySelectorAll(arg)); }
                  else {
                    const inner = arg.trim();
                    if (/^[+~]/.test(inner)) { return []; }
                    nodes = nodes.flatMap((n) => Array.from(n.querySelectorAll(':scope ' + inner)));
                  }
                  break;
                case 'has-text': {
                  const test = matcher(arg);
                  nodes = nodes.filter((n) => test(n.textContent || ''));
                  break;
                }
                case 'min-text-length': {
                  const min = parseInt(arg, 10) || 0;
                  nodes = nodes.filter((n) => (n.textContent || '').length >= min);
                  break;
                }
                case 'matches-css':
                case 'matches-css-before':
                case 'matches-css-after': {
                  const pseudo = op.type === 'matches-css-before' ? '::before'
                    : op.type === 'matches-css-after' ? '::after' : null;
                  const colon = arg.indexOf(':');
                  if (colon < 0) { return []; }
                  const property = arg.slice(0, colon).trim();
                  const test = matcher(arg.slice(colon + 1).trim());
                  nodes = nodes.filter((n) => {
                    try { return test(getComputedStyle(n, pseudo).getPropertyValue(property)); }
                    catch (e) { return false; }
                  });
                  break;
                }
                case 'matches-attr': {
                  const eq = arg.indexOf('=');
                  const nameTest = matcher(eq < 0 ? arg : arg.slice(0, eq));
                  const valueTest = eq < 0 ? null : matcher(arg.slice(eq + 1).replace(/^"(.*)"$/, '$1'));
                  nodes = nodes.filter((n) => Array.from(n.attributes || []).some(
                    (a) => nameTest(a.name) && (valueTest === null || valueTest(a.value))));
                  break;
                }
                case 'matches-path':
                  if (!matcher(arg)(location.pathname + location.search)) { return []; }
                  break;
                case 'upward': {
                  if (/^\d+$/.test(arg)) {
                    const steps = parseInt(arg, 10);
                    nodes = nodes.map((n) => {
                      let up = n;
                      for (let i = 0; i < steps && up; i++) { up = up.parentElement; }
                      return up;
                    });
                  } else {
                    nodes = nodes.map((n) => n.parentElement && n.parentElement.closest(arg));
                  }
                  nodes = nodes.filter(Boolean);
                  break;
                }
                case 'xpath': {
                  const out = [];
                  for (const base of nodes === null ? [document] : nodes) {
                    const result = document.evaluate(arg, base, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
                    for (let i = 0; i < result.snapshotLength; i++) {
                      const item = result.snapshotItem(i);
                      if (item && item.nodeType === 1) { out.push(item); }
                    }
                  }
                  nodes = out;
                  break;
                }
                default:
                  return [];
              }
              if (!nodes || nodes.length === 0) { return []; }
            }
            return nodes || [];
          };
          const act = (el, action, index) => {
            let done = handled.get(el);
            if (!done) { done = new Set(); handled.set(el, done); }
            if (done.has(index)) { return; }
            done.add(index);
            const arg = action && action.arg !== undefined ? String(action.arg) : '';
            switch (action ? action.type : '') {
              case 'remove': el.remove(); break;
              case 'style': el.setAttribute('style', (el.getAttribute('style') || '') + ';' + arg); break;
              case 'remove-attr': el.removeAttribute(arg); break;
              case 'remove-class': el.classList.remove(arg); break;
              default: el.style.setProperty('display', 'none', 'important');
            }
          };
          const runProcedural = () => {
            procedural.forEach((filter, index) => {
              let nodes = [];
              try { nodes = evaluate(filter.selector || []); } catch (e) { return; }
              nodes.forEach((el) => { try { act(el, filter.action, index); } catch (e) {} });
            });
          };

          // ---- generic hiding, lazily
          let exceptions = [];
          let generic = false;
          const seenClasses = new Set();
          const seenIds = new Set();
          let newClasses = [];
          let newIds = [];
          let timer = null;
          let observer = null;
          let poller = null;
          let added = 0;
          const collectFrom = (el) => {
            if (el.id && !seenIds.has(el.id)) { seenIds.add(el.id); newIds.push(el.id); }
            if (el.classList) {
              for (const name of el.classList) {
                if (!seenClasses.has(name)) { seenClasses.add(name); newClasses.push(name); }
              }
            }
          };
          const collect = (root) => {
            if (!root || root.nodeType !== 1) { return; }
            collectFrom(root);
            root.querySelectorAll('[class], [id]').forEach(collectFrom);
          };
          const askGeneric = () => {
            while (newClasses.length > 0 || newIds.length > 0) {
              const classes = newClasses.splice(0, 1000);
              const ids = newIds.splice(0, 1000);
              handler.postMessage({type: 'generic', classes: classes, ids: ids, exceptions: exceptions})
                .then((selectors) => { if (Array.isArray(selectors)) { hideSelectors(selectors); } }, () => {});
            }
          };
          const tick = () => {
            timer = null;
            if (backlog.length > 0) { hideSelectors([]); }
            if (generic) { askGeneric(); }
            if (procedural.length > 0) { runProcedural(); }
          };
          const schedule = () => { if (!timer) { timer = setTimeout(tick, \#(throttleMilliseconds)); } };
          // A hidden page (a background tab, the app in the background) is not walked: the walk
          // runs again as soon as it is shown.
          const poll = () => {
            if (document.hidden) { return; }
            if (generic) { collect(document.documentElement); }
            tick();
          };
          const startObserving = () => {
            if (!window.MutationObserver || observer || poller) { return; }
            observer = new MutationObserver((records) => {
              for (const record of records) {
                if (record.type === 'attributes') { collectFrom(record.target); added += 1; }
                else {
                  record.addedNodes.forEach((node) => { if (generic) { collect(node); } added += 1; });
                }
              }
              if (added > \#(observerNodeLimit)) {
                observer.disconnect();
                observer = null;
                poller = setInterval(poll, \#(pollMilliseconds));
                document.addEventListener('visibilitychange', () => { if (!document.hidden) { poll(); } });
                return;
              }
              schedule();
            });
            observer.observe(document, {childList: true, subtree: true, attributes: true, attributeFilter: ['class', 'id']});
          };

          const start = (found) => {
            if (!found) { return; }
            hideSelectors(found.hide || []);
            procedural = (found.procedural || []).map((text) => {
              try { return JSON.parse(text); } catch (e) { return null; }
            }).filter((f) => f && Array.isArray(f.selector));
            exceptions = found.exceptions || [];
            generic = !found.genericHide;
            if (!generic && procedural.length === 0 && backlog.length === 0) { return; }
            const first = () => {
              if (generic) { collect(document.documentElement); }
              tick();
            };
            first();
            document.addEventListener('DOMContentLoaded', first);
            startObserving();
          };
          handler.postMessage({type: 'resources'}).then(start, () => {});
        })();
        """#
    }
}

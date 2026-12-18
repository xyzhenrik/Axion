import Foundation

/// The request-blocking script (after Brave's `RequestBlockingScript.js`). WebKit content blockers
/// are static, so a page can still reach trackers the compiled lists cannot express: this script
/// runs in the page world of every frame and asks the core, before a request leaves, whether
/// Shields would block it (`ShieldsPageSession.handleRequest`, a `WKScriptMessageHandlerWithReply`).
///
/// - `fetch` rejects with `TypeError('Load failed')`, an asynchronous `XMLHttpRequest` ends with
///   `readystatechange`, `error` and `loadend` (as a network failure does), `navigator.sendBeacon`
///   and `WebSocket` (which Brave leaves alone) are held back or closed.
/// - Answers are cached per page and per request, and any failure to ask lets the request through
///   (Shields must never break a page by itself).
/// - Every message carries the page's random token; the script keeps it in its closure and the core
///   refuses messages without a token it issued, so pages cannot make Shields count requests.
/// - Requests to the page's own host are not asked about unless the level is Aggressive.
///
/// Honest limits: the wrappers are visible to a page that inspects `fetch.toString()`; a
/// `sendBeacon` to an address not asked about yet is held back and sent after the answer (it
/// returns `true` at once, as a queued beacon does), and goes out unasked while the page is
/// hidden (unload beacons cannot wait).
public enum ShieldsRequestScript {
    public static let handler = "axionShieldsRequest"

    public static func source(token: String, checkFirstParty: Bool) -> String {
        #"""
        (() => {
          'use strict';
          if (window.__axionRB) { return; }
          const handler = window.webkit && window.webkit.messageHandlers
            && window.webkit.messageHandlers.\#(handler);
          if (!handler || typeof handler.postMessage !== 'function') { return; }
          try { Object.defineProperty(window, '__axionRB', {value: true}); } catch (e) { return; }
          const post = handler.postMessage.bind(handler);
          const TOKEN = \#(ShieldsJS.literal(token));
          const CHECK_FIRST_PARTY = \#(checkFirstParty ? "true" : "false");
          const known = new Map();
          const asked = new Map();
          const resolveURL = (raw) => {
            try { return new URL(String(raw), document.baseURI); } catch (e) { return null; }
          };
          const relevant = (u) => !!u && /^(https?|wss?):$/.test(u.protocol)
            && (CHECK_FIRST_PARTY || u.host !== location.host);
          const ask = (u, kind) => {
            const key = kind + ' ' + u.href;
            if (known.has(key)) { return Promise.resolve(known.get(key)); }
            let p = asked.get(key);
            if (!p) {
              if (asked.size > 2000) { asked.clear(); }
              if (known.size > 5000) { known.clear(); }
              p = Promise.resolve()
                .then(() => post({token: TOKEN, url: u.href, kind: kind}))
                .then((answer) => answer === true, () => false)
                .then((blocked) => { known.set(key, blocked); return blocked; });
              asked.set(key, p);
            }
            return p;
          };

          const nativeFetch = window.fetch;
          if (typeof nativeFetch === 'function') {
            window.fetch = function (input, init) {
              let u = null;
              try {
                u = resolveURL(typeof input === 'string' || input instanceof URL ? input : input && input.url);
              } catch (e) {}
              if (!relevant(u)) { return nativeFetch.apply(this, arguments); }
              const self = this;
              const args = arguments;
              return ask(u, 'xmlhttprequest').then((blocked) => {
                if (blocked) { throw new TypeError('Load failed'); }
                return nativeFetch.apply(self, args);
              });
            };
          }

          const XHR = window.XMLHttpRequest;
          if (XHR && XHR.prototype) {
            const metas = new WeakMap();
            const nativeOpen = XHR.prototype.open;
            const nativeSend = XHR.prototype.send;
            const nativeAbort = XHR.prototype.abort;
            const fail = (xhr) => {
              try { Object.defineProperty(xhr, 'readyState', {value: 4, configurable: true}); } catch (e) {}
              const fire = (type, progress) => {
                try { xhr.dispatchEvent(progress ? new ProgressEvent(type) : new Event(type)); } catch (e) {}
              };
              fire('readystatechange', false);
              fire('error', true);
              fire('loadend', true);
            };
            XHR.prototype.open = function (method, url, async) {
              try { delete this.readyState; } catch (e) {}
              try {
                metas.set(this, {url: url, async: async === undefined ? true : !!async, aborted: false});
              } catch (e) {}
              return nativeOpen.apply(this, arguments);
            };
            XHR.prototype.abort = function () {
              const meta = metas.get(this);
              if (meta) { meta.aborted = true; }
              return nativeAbort.apply(this, arguments);
            };
            XHR.prototype.send = function (body) {
              const meta = metas.get(this);
              const u = meta && meta.async ? resolveURL(meta.url) : null;
              if (!relevant(u)) { return nativeSend.apply(this, arguments); }
              const xhr = this;
              ask(u, 'xmlhttprequest').then((blocked) => {
                if (meta.aborted || metas.get(xhr) !== meta) { return; }
                if (blocked) { fail(xhr); return; }
                try { nativeSend.call(xhr, body); } catch (e) {}
              });
            };
          }

          if (typeof navigator.sendBeacon === 'function') {
            const nativeBeacon = navigator.sendBeacon;
            navigator.sendBeacon = function (url, data) {
              let u = null;
              try { u = resolveURL(url); } catch (e) {}
              if (!relevant(u)) { return nativeBeacon.apply(this, arguments); }
              const key = 'ping ' + u.href;
              if (known.has(key)) { return known.get(key) ? false : nativeBeacon.apply(this, arguments); }
              if (document.visibilityState === 'hidden') { return nativeBeacon.apply(this, arguments); }
              const self = this;
              const args = arguments;
              ask(u, 'ping').then((blocked) => {
                if (!blocked) { try { nativeBeacon.apply(self, args); } catch (e) {} }
              });
              return true;
            };
          }

          const NativeSocket = window.WebSocket;
          if (typeof NativeSocket === 'function') {
            const Wrapped = function (url, protocols) {
              const u = resolveURL(url);
              const make = (address) => (protocols === undefined
                ? new NativeSocket(address) : new NativeSocket(address, protocols));
              if (!relevant(u)) { return make(url); }
              const known_ = known.get('websocket ' + u.href);
              // A socket to a blocked address fails at once, like a refused connection.
              if (known_ === true) { return make('ws://0.0.0.0:1/'); }
              const socket = make(url);
              if (known_ === undefined) {
                ask(u, 'websocket').then((blocked) => {
                  if (blocked) { try { socket.close(); } catch (e) {} }
                });
              }
              return socket;
            };
            Wrapped.prototype = NativeSocket.prototype;
            ['CONNECTING', 'OPEN', 'CLOSING', 'CLOSED'].forEach((k) => { Wrapped[k] = NativeSocket[k]; });
            window.WebSocket = Wrapped;
          }
        })();
        """#
    }
}

/// Small helpers for building scripts.
public enum ShieldsJS {
    /// `text` as a double-quoted JavaScript string literal that is safe to embed in a script (and
    /// in HTML: `<` is escaped).
    public static func literal(_ text: String) -> String {
        var out = "\""
        for scalar in text.unicodeScalars {
            switch scalar {
            case "\"": out += "\\\""
            case "\\": out += "\\\\"
            case "\n": out += "\\n"
            case "\r": out += "\\r"
            case "<": out += "\\u003c"
            case "\u{2028}": out += "\\u2028"
            case "\u{2029}": out += "\\u2029"
            default:
                if scalar.value < 0x20 {
                    out += String(format: "\\u%04x", scalar.value)
                } else {
                    out.unicodeScalars.append(scalar)
                }
            }
        }
        return out + "\""
    }
}

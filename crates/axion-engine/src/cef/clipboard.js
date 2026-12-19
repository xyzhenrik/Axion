// Axion clipboard helper. Injected into every frame as it starts loading, only where Chromium
// cannot put text on the desktop clipboard itself (off-screen Chromium on Wayland has no surface
// with keyboard focus, and Wayland lets only the focused client set the clipboard). The page's
// own copy still runs as usual; when Chromium accepts it (or refuses it only for lack of window
// focus, after a click), the text is reported to the
// browser (a console message the engine swallows), which sets the desktop clipboard.
//
// `__AXION_NONCE__` is a secret of this run, so a page cannot fake a report, and
// `__AXION_MAX__` the longest text reported (UTF-16 units).
(function () {
  'use strict';
  var KEY = '__axionClipboard';
  if (window[KEY]) return;
  Object.defineProperty(window, KEY, { value: true });
  var PREFIX = '\u0001axion-clipboard:__AXION_NONCE__:';
  var MAX = __AXION_MAX__;
  // Whether copies and reads go through Axion (else only `navigator.share()` does).
  var COPIES = __AXION_COPIES__;
  var report = console.debug.bind(console);
  var activation = function () {
    return !!(navigator.userActivation && navigator.userActivation.isActive);
  };

  function send(text, html) {
    if (!COPIES) return;
    try {
      var message = {};
      if (typeof text === 'string' && text) message.text = text.slice(0, MAX);
      if (typeof html === 'string' && html) message.html = html.slice(0, MAX);
      if (message.text !== undefined || message.html !== undefined) report(PREFIX + JSON.stringify(message));
    } catch (e) { /* nothing to report */ }
  }

  // The selection as `copy` would take it: text of a field, else the document's selection.
  function fieldSelection() {
    var el = document.activeElement;
    while (el && el.shadowRoot && el.shadowRoot.activeElement) el = el.shadowRoot.activeElement;
    try {
      if (el && typeof el.selectionStart === 'number' && el.selectionEnd > el.selectionStart) {
        return el.value.slice(el.selectionStart, el.selectionEnd);
      }
    } catch (e) { /* a field type without a selection */ }
    return '';
  }

  function selectedText() {
    var field = fieldSelection();
    if (field) return field;
    var selection = window.getSelection && window.getSelection();
    return selection ? selection.toString() : '';
  }

  function selectedHtml() {
    var selection = window.getSelection && window.getSelection();
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) return '';
    var box = document.createElement('div');
    for (var i = 0; i < selection.rangeCount; i++) box.appendChild(selection.getRangeAt(i).cloneContents());
    return box.innerHTML;
  }

  // navigator.share(): Chromium on Linux has none, and sites then hide their Share button or
  // fall back to copying. Here it copies what is shared and Axion says so.
  if (typeof navigator.share !== 'function') {
    var shareData = function (data) {
      var out = {};
      ['title', 'text', 'url'].forEach(function (k) {
        if (data && data[k] !== undefined && data[k] !== null) out[k] = String(data[k]).slice(0, MAX);
      });
      return out;
    };
    var canShare = function (data) {
      var d = shareData(data);
      return !!(d.title || d.text || d.url) && !(data && data.files && data.files.length);
    };
    Object.defineProperty(Navigator.prototype, 'canShare', {
      value: function (data) { return canShare(data); }, configurable: true, writable: true, enumerable: true,
    });
    Object.defineProperty(Navigator.prototype, 'share', {
      value: function (data) {
        if (!activation()) {
          return Promise.reject(new DOMException('Must be handling a user gesture to perform a share request.', 'NotAllowedError'));
        }
        if (!canShare(data)) return Promise.reject(new TypeError('Invalid share data'));
        try { report(PREFIX + JSON.stringify({ share: shareData(data) })); } catch (e) { /* nothing to share */ }
        return Promise.resolve();
      },
      configurable: true, writable: true, enumerable: true,
    });
  }

  // navigator.clipboard.writeText(text)
  var proto = window.Clipboard && Clipboard.prototype;
  if (proto && typeof proto.writeText === 'function') {
    var rawWriteText = proto.writeText;
    proto.writeText = function (text) {
      var active = activation();
      var done = function () { send(String(text)); };
      var result = rawWriteText.apply(this, arguments);
      // What Chromium accepts is copied; what it refuses only because its window has no focus
      // on the desktop is copied too when a click or key press asked for it.
      return result.then(function (value) { done(); return value; }, function (error) {
        if (active && error && error.name === 'NotAllowedError') { done(); return undefined; }
        throw error;
      });
    };
  }

  // Reading: Chromium (after the page's permission) sees an empty clipboard where the desktop
  // only shows it to the focused client, so the browser reads it and answers by id.
  var waiting = {};
  var HOST_WAIT_MS = __AXION_READ_WAIT__;
  var HOST_ASK_MS = __AXION_READ_ASK__;
  function notAllowed() {
    return new DOMException('Read permission denied.', 'NotAllowedError');
  }
  // A read Chromium refused only because its window has no focus on the desktop, after a click.
  function unfocused(error, active) {
    return active && error && error.name === 'NotAllowedError' && !document.hasFocus();
  }
  Object.defineProperty(window, '__axionClipboardReply', {
    value: function (id, text, html, allowed) {
      var done = waiting[id];
      if (done) { delete waiting[id]; done({ text: text, html: html, allowed: allowed !== false }); }
    },
  });
  // `ask`: Chromium refused before the permission (no focus), so the browser asks the user.
  function hostRead(ask) {
    return new Promise(function (resolve) {
      if (!COPIES) { resolve(null); return; }
      var id = Math.random().toString(36).slice(2, 12) + Date.now().toString(36);
      waiting[id] = resolve;
      report(PREFIX + JSON.stringify({ read: id, ask: !!ask }));
      setTimeout(function () {
        if (waiting[id]) { delete waiting[id]; resolve(null); }
      }, ask ? HOST_ASK_MS : HOST_WAIT_MS);
    });
  }
  if (proto && typeof proto.readText === 'function') {
    var rawReadText = proto.readText;
    proto.readText = function () {
      var active = activation();
      // Chromium's own answer first: it carries the permission and its errors.
      return rawReadText.apply(this, arguments).then(function (value) {
        if (value) return value;
        return hostRead(false).then(function (got) { return got && typeof got.text === 'string' ? got.text : value; });
      }, function (error) {
        if (!unfocused(error, active)) throw error;
        return hostRead(true).then(function (got) {
          if (!got || !got.allowed) throw notAllowed();
          return typeof got.text === 'string' ? got.text : '';
        });
      });
    };
  }
  if (proto && typeof proto.read === 'function') {
    var rawRead = proto.read;
    var items = function (got, fallback) {
      var parts = {};
      if (typeof got.text === 'string' && got.text) parts['text/plain'] = new Blob([got.text], { type: 'text/plain' });
      if (typeof got.html === 'string' && got.html) parts['text/html'] = new Blob([got.html], { type: 'text/html' });
      return Object.keys(parts).length ? [new ClipboardItem(parts)] : fallback;
    };
    proto.read = function () {
      var active = activation();
      return rawRead.apply(this, arguments).then(function (list) {
        if (list && list.length) return list;
        return hostRead(false).then(function (got) { return got ? items(got, list) : list; });
      }, function (error) {
        if (!unfocused(error, active)) throw error;
        return hostRead(true).then(function (got) {
          if (!got || !got.allowed) throw notAllowed();
          return items(got, []);
        });
      });
    };
  }

  // navigator.clipboard.write([new ClipboardItem({'text/plain': ..., 'text/html': ...})])
  if (proto && typeof proto.write === 'function') {
    var rawWrite = proto.write;
    proto.write = function (items) {
      var active = activation();
      var done = function () {
        var list = Array.prototype.slice.call(items || []);
        Promise.all(list.map(function (item) {
          var read = function (type) {
            return item.types.indexOf(type) < 0 ? Promise.resolve('')
              : item.getType(type).then(function (blob) { return blob.text(); });
          };
          return Promise.all([read('text/plain'), read('text/html')]);
        })).then(function (all) {
          for (var i = 0; i < all.length; i++) {
            if (all[i][0] || all[i][1]) { send(all[i][0], all[i][1]); return; }
          }
        }, function () { /* an item that cannot be read as text: nothing to hand over */ });
      };
      var result = rawWrite.apply(this, arguments);
      return result.then(function (value) { done(); return value; }, function (error) {
        if (active && error && error.name === 'NotAllowedError') { done(); return undefined; }
        throw error;
      });
    };
  }


  // document.execCommand('copy' | 'cut'), the way of every "copy" button before the async API,
  // and the copies the user asks for (Ctrl+C, the context menu).
  //
  // Chromium runs a `copy` event first, and the page may take over: fill `clipboardData` and
  // `preventDefault()` (what stays is the page's data), or let the selection be copied. Pages
  // also stop the event on its way up (the `copy-to-clipboard` package, behind most React
  // "copy" buttons, does `event.stopPropagation()` on its own element), so a listener on
  // `window` in the bubble phase never sees it. The listener here is in the capture phase, the
  // first to run: it notes the selection (as Chromium would copy it) and, through
  // `DataTransfer.setData`, what the page puts on the event; the outcome is read once the event
  // has been dispatched.
  var inExec = false;
  var current = null;
  var rawSetData = DataTransfer.prototype.setData;
  var rawClearData = DataTransfer.prototype.clearData;
  DataTransfer.prototype.setData = function (type, value) {
    if (current && this === current.data) {
      var kind = String(type).toLowerCase();
      if (kind === 'text/plain' || kind === 'text') current.text = String(value);
      else if (kind === 'text/html') current.html = String(value);
    }
    return rawSetData.apply(this, arguments);
  };
  DataTransfer.prototype.clearData = function (type) {
    if (current && this === current.data) {
      var kind = type === undefined ? '' : String(type).toLowerCase();
      if (!kind || kind === 'text/plain' || kind === 'text') current.text = '';
      if (!kind || kind === 'text/html') current.html = '';
    }
    return rawClearData.apply(this, arguments);
  };
  window.addEventListener('copy', begin, true);
  window.addEventListener('cut', begin, true);
  function begin(event) {
    if (current && current.event === event) return;
    var field = fieldSelection();
    current = {
      event: event, data: event.clipboardData, text: '', html: '',
      selText: field || selectedText(), selHtml: field ? '' : selectedHtml(),
    };
    // A copy the user asked for has no caller to finish it: after the event.
    if (!inExec) {
      var mine = current;
      setTimeout(function () {
        if (current === mine) current = null;
        var user = outcome(mine);
        if (user.text || user.html) send(user.text, user.html);
      }, 0);
    }
  }
  // What the copy puts on the clipboard: the page's data when it took the event over, else the
  // selection.
  function outcome(note) {
    if (note.event.defaultPrevented) return { text: note.text, html: note.html };
    if (note.selText || note.selHtml) return { text: note.selText, html: note.selHtml };
    return { text: note.text, html: note.html };
  }
  // Runs the copy event of an `execCommand` and returns what it copied (null: no event ran).
  function viaExec(run) {
    inExec = true;
    current = null;
    var ok;
    try {
      ok = run();
    } finally {
      inExec = false;
    }
    var note = current;
    current = null;
    return { ok: ok, taken: note ? outcome(note) : null };
  }
  var rawExec = Document.prototype.execCommand;
  Document.prototype.execCommand = function (command) {
    var name = String(command).toLowerCase();
    if (name !== 'copy' && name !== 'cut') return rawExec.apply(this, arguments);
    var active = activation();
    var self = this;
    var args = arguments;
    var result = viaExec(function () { return rawExec.apply(self, args); });
    if (!result.ok && active && name === 'copy' && !document.hasFocus()) {
      // Chromium refuses a copy while its window has no focus on the desktop. The copy event
      // is the page's chance to fill the clipboard itself, so it still gets to run.
      var again = viaExec(function () {
        try {
          var event = new ClipboardEvent('copy', {
            clipboardData: new DataTransfer(), bubbles: true, cancelable: true, composed: true,
          });
          (document.activeElement || document.body).dispatchEvent(event);
        } catch (e) { /* no copy event to run */ }
        return false;
      });
      if (again.taken && (again.taken.text || again.taken.html)) {
        send(again.taken.text, again.taken.html);
        return true;
      }
      return result.ok;
    }
    if (result.ok && result.taken && (result.taken.text || result.taken.html)) {
      send(result.taken.text, result.taken.html);
    }
    return result.ok;
  };
})();

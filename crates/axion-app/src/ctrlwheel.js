// Axion Ctrl+wheel bridge. Injected into every frame. Axion zooms the page on Ctrl+wheel (and on
// a pinch, which Chromium also delivers as a wheel event with ctrlKey), but, as in Chromium, only
// when the page did not use the event itself: charts, maps, editors and viewers call
// `preventDefault()` and zoom their own content. The browser sends the wheel event to the page
// first; this reports for every trusted wheel event with ctrlKey whether the page consumed it
// (a console message the engine swallows): "<frame>:<sequence>:<1 consumed | 0 free>:<deltaY>".
// Chromium merges wheel events that arrive in one frame (their deltas add up): the delta tells
// the browser how many of the events it sent this answer is for.
// The listeners are passive on purpose: a non-passive one would make every wheel event of every
// page wait for the main thread. `defaultPrevented` is still the page's own call.
(function () {
  'use strict';
  var KEY = '__axionCtrlWheel';
  if (window[KEY]) return;
  Object.defineProperty(window, KEY, { value: true });
  var PREFIX = '\u0001axion:ctrlwheel:';
  var report = console.debug.bind(console);
  var frame = Math.floor(Math.random() * 0xffffff).toString(16);
  var seq = 0;
  var current = null;

  function send(record) {
    if (record.sent) return;
    record.sent = true;
    try {
      report(PREFIX + frame + ':' + record.seq + ':' + (record.event.defaultPrevented ? '1' : '0') +
             ':' + Math.round(record.event.deltaY || 0));
    } catch (e) { /* nothing to report */ }
  }

  // First of all: the event is on its way to the page. A timer settles events whose bubbling a
  // page stopped before the late listener below.
  addEventListener('wheel', function (event) {
    if (!event.isTrusted || !event.ctrlKey) return;
    var record = { seq: ++seq, event: event, sent: false };
    current = record;
    setTimeout(function () { send(record); }, 0);
  }, { capture: true, passive: true });

  // Last on the way back: after the handlers of the target and of the document and window that
  // were added before this script ran.
  addEventListener('wheel', function (event) {
    if (current && current.event === event) send(current);
  }, { capture: false, passive: true });
})();

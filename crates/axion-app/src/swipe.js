// Axion swipe bridge. Injected into every frame. A sideways touchpad swipe goes back or forward
// in the history only when the page does not use it: it is not over something that scrolls
// sideways (and has room to scroll that way), and the page did not ask to keep the gesture with
// `overscroll-behavior-x`. Pages cannot be asked from outside in time, so this watches the wheel
// events that reach the page and tells the browser (a console message the engine swallows) for
// the first sideways one, and again at most every __AXION_GAP__ ms: "0" the page scrolls (or
// holds the gesture), "1" it is free for a swipe.
(function () {
  'use strict';
  var KEY = '__axionSwipe';
  if (window[KEY]) return;
  Object.defineProperty(window, KEY, { value: true });
  var PREFIX = '\u0001axion:swipe:';
  var GAP = __AXION_GAP__;
  var report = console.debug.bind(console);
  var last = -1e9;

  function isRoot(el) {
    return el === document.documentElement || el === document.body || el === document.scrollingElement;
  }

  // Whether `el` scrolls sideways towards `right` (true), cannot any more (false), or does not
  // scroll sideways at all (null).
  function scrolls(el, right) {
    var style = getComputedStyle(el);
    var overflow = style.overflowX;
    var root = isRoot(el);
    if (root) {
      el = document.scrollingElement || document.documentElement;
      overflow = getComputedStyle(document.documentElement).overflowX;
      if (overflow === 'visible') overflow = 'auto';
    }
    if (overflow !== 'auto' && overflow !== 'scroll' && overflow !== 'overlay') return null;
    var room = el.scrollWidth - el.clientWidth;
    if (room <= 1) return null;
    var at = el.scrollLeft;
    return right ? at < room - 1 : at > 1;
  }

  function keeps(el) {
    var behavior = getComputedStyle(el).overscrollBehaviorX;
    return behavior === 'contain' || behavior === 'none';
  }

  function free(event) {
    var right = event.deltaX > 0;
    var path = event.composedPath ? event.composedPath() : [event.target];
    for (var i = 0; i < path.length; i++) {
      var el = path[i];
      if (!(el instanceof Element)) continue;
      var moves = scrolls(el, right);
      if (moves === true) return false;
      // At its edge: the scroller passes the gesture on unless it keeps it.
      if (moves === false && keeps(el)) return false;
    }
    return !(keeps(document.documentElement) || (document.body && keeps(document.body)));
  }

  addEventListener('wheel', function (event) {
    if (!event.isTrusted || event.ctrlKey) return;
    if (Math.abs(event.deltaX) <= Math.abs(event.deltaY)) return;
    if (event.timeStamp - last < GAP) return;
    last = event.timeStamp;
    var answer;
    try { answer = free(event); } catch (e) { answer = true; }
    try { report(PREFIX + (answer ? '1' : '0')); } catch (e) { /* nothing to report */ }
  }, { capture: true, passive: true });
})();

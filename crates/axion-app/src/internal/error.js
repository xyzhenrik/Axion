// The "Can't open page" page. It runs in two places: as the script of axion://error/ (a load that
// never got an answer; the data is in the address) and inside Chromium's error document of a
// failed load, where Axion injects it with `window.__axError = { params, strings }` first. It uses
// nothing of the page helpers (`ax`) when injected, and needs no channel to the browser: Try
// Again loads the address again, the search offer is a link.
(function () {
  'use strict';
  var injected = window.__axError || null;
  var params = {};
  var strings = null;
  if (injected) {
    params = injected.params || {};
    strings = injected.strings || {};
  } else {
    new URLSearchParams(location.search).forEach(function (v, k) { params[k] = v; });
  }

  function t(key, vars) {
    var s;
    if (strings) s = Object.prototype.hasOwnProperty.call(strings, key) ? strings[key] : key;
    else s = window.ax.t(key);
    if (vars) Object.keys(vars).forEach(function (k) { s = s.split('{' + k + '}').join(String(vars[k])); });
    return s;
  }

  function h(tag, props) {
    var node = document.createElement(tag);
    Object.keys(props || {}).forEach(function (k) {
      var v = props[k];
      if (v === undefined || v === null || v === false) return;
      if (k === 'text') node.textContent = v;
      else if (k === 'class') node.className = v;
      else if (k.slice(0, 2) === 'on') node.addEventListener(k.slice(2), v);
      else node.setAttribute(k, v);
    });
    for (var i = 2; i < arguments.length; i++) {
      var child = arguments[i];
      if (child) node.appendChild(child);
    }
    return node;
  }

  var kind = params.k || 'other';
  var target = params.u || '';
  var host = '';
  try {
    var parsed = new URL(target);
    host = parsed.protocol === 'file:' ? '' : parsed.host.replace(/^www\./, '');
  } catch (e) { host = ''; }

  // One simple line drawing per kind (own drawings, 24 x 24).
  var glyphs = {
    notfound: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3.5 12h17M12 3c2.4 2.5 3.6 5.5 3.6 9S14.4 18.5 12 21c-2.4-2.5-3.6-5.5-3.6-9S9.6 5.5 12 3zM4.5 4.5l15 15',
    refused: 'M9 3v5M15 3v5M7 8h10v3a5 5 0 0 1-10 0V8zM12 16v5M4 4l16 16',
    timeout: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7v5l3.2 2',
    offline: 'M3 9.5a14 14 0 0 1 18 0M6 13a9.5 9.5 0 0 1 12 0M9.2 16.4a5 5 0 0 1 5.6 0M12 19.6v.01M4 4l16 16',
    unreachable: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7.5v5M12 15.8v.01',
    secure: 'M7 11V8a5 5 0 0 1 10 0v3M6 11h12v9H6zM12 14.5v2.5',
    blocked: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM5.6 5.6l12.8 12.8',
    redirects: 'M4 8h11a4 4 0 0 1 0 8H8M8 12l-4 4 4 4M4 16h11',
    response: 'M5 3.5h10l4 4v13H5zM15 3.5v4h4M9 12.5l6 5M15 12.5l-6 5',
    missing: 'M5 3.5h10l4 4v13H5zM15 3.5v4h4M9.5 16c1-1.4 4-1.4 5 0M9.5 11.5h.01M14.5 11.5h.01',
    proxy: 'M4 8h16v8H4zM8 12h.01M12 12h.01M16 12h.01M12 4v4M12 16v4',
    other: 'M12 3.2 2.8 19.2h18.4L12 3.2zM12 9.4v4.6M12 16.6v.4'
  };

  function glyph() {
    var ns = 'http://www.w3.org/2000/svg';
    var svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('class', 'err-glyph');
    var p = document.createElementNS(ns, 'path');
    p.setAttribute('d', glyphs[kind] || glyphs.other);
    svg.appendChild(p);
    return svg;
  }

  function tryAgain() {
    // Only a web address is loaded again, never one of Axion's pages. The page's entry is
    // replaced by the result, so Back still leads to the page before it.
    if (/^(https?|ftp|file):/i.test(target)) location.replace(target);
  }

  function safeLink(url) { return /^https?:\/\//i.test(url) ? url : ''; }

  var title = t('title_' + kind);
  if (title === 'title_' + kind) title = t('title_other');
  var bodyKey = host || kind === 'missing' ? 'body_' + kind : 'body_nohost';
  var body = t(bodyKey, { host: host });
  var hint = t('hint_' + kind);
  if (hint === 'hint_' + kind) hint = t('hint_other');

  var root = h('main', { class: 'err-page' });
  root.appendChild(glyph());
  root.appendChild(h('h1', { text: title }));
  root.appendChild(h('p', { class: 'err-body', text: body }));
  root.appendChild(h('p', { class: 'err-hint', text: hint }));

  var actions = h('div', { class: 'toolbar err-actions' },
    h('button', { class: 'btn primary', type: 'button', text: t('Try Again'), onclick: tryAgain }));
  var search = safeLink(params.s || '');
  if (search && params.q) {
    actions.appendChild(h('a', { class: 'btn', href: search, text: t('Search for', { text: params.q }) }));
  }
  root.appendChild(actions);

  var facts = h('dl', { class: 'facts' },
    h('dt', { text: t('Address') }), h('dd', { class: 'mono', text: target }),
    h('dt', { text: t('Error') }), h('dd', { class: 'mono', text: params.n ? params.n + ' (' + params.c + ')' : '' }));
  root.appendChild(h('section', { class: 'card err-facts' }, facts));

  document.body.appendChild(root);
  document.title = t('__title');
  if (!injected && window.axionPage) window.axionPage.render = function () {};
})();

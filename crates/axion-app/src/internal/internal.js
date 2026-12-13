// Shared helpers of Axion's own pages. Each page script (served as /page.js) defines
// `window.axionPage = { render(data) }`; the browser calls `axionPage.refresh()` when its data
// changed. Data is pulled from /api/data, actions go to the browser with ax.send().
(function () {
  'use strict';
  var strings = {};
  try {
    strings = JSON.parse(document.getElementById('i18n').textContent);
  } catch (e) { /* the page still works with its keys */ }

  function t(key, vars) {
    var s = Object.prototype.hasOwnProperty.call(strings, key) ? strings[key] : key;
    if (vars) {
      Object.keys(vars).forEach(function (k) { s = s.split('{' + k + '}').join(String(vars[k])); });
    }
    return s;
  }

  // el('div', {class: 'row', onclick: fn}, child, 'text', ...) builds DOM without innerHTML.
  function el(tag, props) {
    var node = document.createElement(tag);
    if (props) {
      Object.keys(props).forEach(function (k) {
        var v = props[k];
        if (v === undefined || v === null || v === false) return;
        if (k === 'class') node.className = v;
        else if (k === 'text') node.textContent = v;
        else if (k.slice(0, 2) === 'on') node.addEventListener(k.slice(2), v);
        else if (k === 'value' || k === 'checked' || k === 'disabled' || k === 'hidden') node[k] = v;
        else node.setAttribute(k, v === true ? '' : v);
      });
    }
    for (var i = 2; i < arguments.length; i++) append(node, arguments[i]);
    return node;
  }
  function append(node, child) {
    if (child === undefined || child === null || child === false) return;
    if (Array.isArray(child)) { child.forEach(function (c) { append(node, c); }); return; }
    node.appendChild(typeof child === 'object' ? child : document.createTextNode(String(child)));
  }

  function send(message) {
    return fetch('/api/message', { method: 'POST', body: JSON.stringify(message) });
  }

  var last = null;
  function pull() {
    return fetch('/api/data', { cache: 'no-store' }).then(function (r) {
      if (!r.ok) throw new Error('no data');
      return r.json();
    }).then(function (data) {
      last = data;
      if (window.axionPage && window.axionPage.render) window.axionPage.render(data);
    }).catch(function () {
      // The browser has not published data yet: ask for it, it calls refresh() when ready.
      send({ action: 'load' });
    });
  }

  function bytes(n) {
    if (n === null || n === undefined || n < 0) return '-';
    var units = ['B', 'KB', 'MB', 'GB', 'TB'];
    var i = 0;
    var v = n;
    while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
    return (i === 0 ? v.toFixed(0) : v >= 100 ? v.toFixed(0) : v.toFixed(1)) + ' ' + units[i];
  }

  function switchControl(checked, onchange, label) {
    var input = el('input', { type: 'checkbox', checked: !!checked, 'aria-label': label || '' });
    input.addEventListener('change', function () { onchange(input.checked); });
    return el('label', { class: 'switch' }, input, el('span'));
  }

  // An empty list: a centred glyph, a title and one line (`kind`: bookmark | puzzle).
  var glyphs = {
    bookmark: 'M7 3.5h10a1.5 1.5 0 0 1 1.5 1.5v15.2l-6.5-4.4-6.5 4.4V5A1.5 1.5 0 0 1 7 3.5z',
    puzzle: 'M9 4a2 2 0 1 1 4 0v1.5h4.5V10H19a2 2 0 1 1 0 4h-1.5v5.5H13V18a2 2 0 1 0-4 0v1.5H4.5V14H6a2 2 0 1 0 0-4H4.5V5.5H9z'
  };
  function emptyState(kind, title, line) {
    var ns = 'http://www.w3.org/2000/svg';
    var svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('class', 'empty-glyph');
    var path = document.createElementNS(ns, 'path');
    path.setAttribute('d', glyphs[kind] || glyphs.bookmark);
    svg.appendChild(path);
    return el('div', { class: 'empty' }, svg,
      el('div', { class: 'empty-title', text: title }),
      el('div', { class: 'empty-line', text: line }));
  }

  window.ax = {
    emptyState: emptyState, t: t, el: el, send: send, pull: pull, bytes: bytes, switchControl: switchControl,
    data: function () { return last; }
  };
  window.axionPage = window.axionPage || {};
  window.axionPage.refresh = pull;
  document.title = t('__title');
  document.addEventListener('DOMContentLoaded', function () {
    var script = document.createElement('script');
    script.src = '/page.js';
    script.onload = pull;
    document.body.appendChild(script);
  });
})();

// A page of titled sections of label/value rows (About, Components), with optional buttons.
(function () {
  'use strict';
  var el = ax.el, t = ax.t;
  var root = el('main');
  document.body.appendChild(root);

  function value(v) {
    if (v && typeof v === 'object') {
      return el('span', { class: 'badge ' + (v.tone || ''), text: v.text });
    }
    return v;
  }

  window.axionPage.render = function (d) {
    root.textContent = '';
    root.appendChild(el('header', { class: 'top' }, el('h1', { text: d.title }),
      (d.buttons || []).map(function (b) {
        return el('button', { class: 'btn' + (b.primary ? ' primary' : ''), text: b.label, onclick: function () { ax.send({ action: b.action }); } });
      })));
    if (d.lead) root.appendChild(el('p', { class: 'sub', text: d.lead }));
    d.sections.forEach(function (s) {
      var dl = el('dl', { class: 'facts' });
      s.rows.forEach(function (r) {
        dl.appendChild(el('dt', { text: r[0] }));
        dl.appendChild(el('dd', { class: r[2] ? 'mono' : '' }, value(r[1])));
      });
      var buttons = (s.buttons || []).map(function (b) {
        return el('button', { class: 'btn', text: b.label, onclick: function () { ax.send(Object.assign({ action: b.action }, b.args || {})); } });
      });
      root.appendChild(el('section', { class: 'card' }, s.title ? el('h2', { text: s.title }) : null,
        s.rows.length ? dl : null,
        buttons.length ? el('div', { class: 'row toolbar' }, buttons) : null));
    });
  };
})();

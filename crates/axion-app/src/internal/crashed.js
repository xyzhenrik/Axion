// The "This page crashed" page. Everything it shows is in its own address (?u=page address&
// r=what the engine reported); the browser re-reads the address itself before it reloads.
(function () {
  'use strict';
  var el = ax.el, t = ax.t;
  var q = new URLSearchParams(location.search);
  var target = q.get('u') || '';
  var reason = q.get('r') || '';
  var host = '';
  try { host = new URL(target).hostname; } catch (e) { host = ''; }

  var root = el('main', { class: 'warn-page' });
  document.body.appendChild(root);
  document.body.classList.add('warn-soft');
  document.title = t('title');

  var ns = 'http://www.w3.org/2000/svg';
  var svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('class', 'warn-glyph');
  var p = document.createElementNS(ns, 'path');
  p.setAttribute('d', 'M5 3.5h14v17H5zM9 9.5h.01M15 9.5h.01M9 16c1-1.4 5-1.4 6 0');
  svg.appendChild(p);

  var details = el('section', { class: 'card warn-details', hidden: true },
    el('dl', { class: 'facts' }, [
      el('dt', { text: t('Address') }), el('dd', { class: 'mono', text: target }),
      el('dt', { text: t('Reason') }), el('dd', { class: 'mono', text: reason }),
    ]));
  var detailsButton = el('button', { class: 'btn', text: t('Details'), onclick: function () {
    details.hidden = !details.hidden;
    detailsButton.textContent = t(details.hidden ? 'Details' : 'Hide details');
  } });

  root.appendChild(svg);
  root.appendChild(el('h1', { text: t('title') }));
  root.appendChild(el('p', { class: 'warn-body', text: host ? t('body', { host: host }) : t('body_unknown') }));
  root.appendChild(el('div', { class: 'toolbar warn-actions' },
    el('button', { class: 'btn primary', text: t('Reload'), onclick: function () { ax.send({ action: 'reload' }); } }),
    detailsButton));
  root.appendChild(details);

  window.axionPage.render = function () {};
})();

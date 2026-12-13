// The Safe Browsing warning page. Everything it shows is in its own address (?k=kind&u=address&
// m=matched entry&l=list name&t=list time); the browser re-reads the address itself before it acts.
(function () {
  'use strict';
  var el = ax.el, t = ax.t;
  var q = new URLSearchParams(location.search);
  var kind = q.get('k') || 'phishing';
  var target = q.get('u') || '';
  var matched = q.get('m') || '';
  var list = q.get('l') || '';
  var updated = parseInt(q.get('t') || '0', 10) || 0;
  var soft = kind === 'deceptive' || kind === 'lookalike';
  var host = '';
  try { host = new URL(target).hostname; } catch (e) { host = target; }

  var root = el('main', { class: 'warn-page' });
  document.body.appendChild(root);
  document.body.classList.add(soft ? 'warn-soft' : 'warn-hard');

  var title = t('title_' + kind);
  document.title = title;
  var bodyKey = 'body_' + kind;
  if (kind === 'lookalike' && /^[\x20-\x7e]+$/.test(matched)) bodyKey = 'body_lookalike_site';
  var vars = { host: host, matched: matched };

  function glyph() {
    var ns = 'http://www.w3.org/2000/svg';
    var svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('class', 'warn-glyph');
    var p = document.createElementNS(ns, 'path');
    p.setAttribute('d', 'M12 3.2 2.8 19.2h18.4L12 3.2zM12 9.4v4.6M12 16.6v.4');
    svg.appendChild(p);
    return svg;
  }

  function row(label, value, mono) {
    return [el('dt', { text: label }), el('dd', { class: mono ? 'mono' : '', text: value })];
  }

  var details = el('section', { class: 'card warn-details', hidden: true });
  var rows = [];
  rows.push(row(t('Address'), target, true));
  if (!soft) {
    rows.push(row(t('Matched entry'), matched, true));
    rows.push(row(t('List'), list));
    if (updated) rows.push(row(t('List updated'), new Date(updated * 1000).toLocaleString(document.documentElement.lang || undefined)));
  } else if (matched) {
    rows.push(row(t('Matched entry'), matched, true));
  }
  rows.push(row(t('Why is this blocked?'), t(soft ? 'why_heuristic' : 'why_list')));
  details.appendChild(el('dl', { class: 'facts' }, rows));

  var confirm = el('section', { class: 'card warn-confirm', hidden: true });
  var remember = el('input', { type: 'checkbox', id: 'remember' });
  confirm.appendChild(el('div', { class: 'row' },
    el('div', { class: 'grow wrap-text', text: t('confirm_visit', vars) })));
  confirm.appendChild(el('label', { class: 'row', for: 'remember' }, remember,
    el('span', { class: 'grow', text: t('Always allow this site') })));
  confirm.appendChild(el('div', { class: 'row toolbar' },
    el('button', { class: 'btn danger', text: t('Visit {host}', vars),
      onclick: function () { ax.send({ action: 'proceed', remember: remember.checked }); } }),
    el('button', { class: 'btn', text: t('Cancel'), onclick: function () { confirm.hidden = true; } })));

  var detailsButton = el('button', { class: 'btn', text: t('Details'), onclick: function () {
    details.hidden = !details.hidden;
    detailsButton.textContent = t(details.hidden ? 'Details' : 'Hide details');
  } });

  var actions = el('div', { class: 'toolbar warn-actions' },
    el('button', { class: 'btn primary', text: t('Back to safety'), onclick: function () { ax.send({ action: 'back' }); } }),
    detailsButton);

  var small = el('div', { class: 'warn-small' });
  if (soft) {
    small.appendChild(el('button', { class: 'link', text: t('Continue anyway'),
      onclick: function () { ax.send({ action: 'proceed', remember: false }); } }));
  } else {
    small.appendChild(el('button', { class: 'link', text: t('Visit this site anyway'),
      onclick: function () { confirm.hidden = false; } }));
    small.appendChild(el('button', { class: 'link', text: t('Report a false positive'),
      onclick: function () { ax.send({ action: 'report' }); } }));
  }

  root.appendChild(glyph());
  root.appendChild(el('h1', { text: title }));
  root.appendChild(el('p', { class: 'warn-body', text: t(bodyKey, vars) }));
  root.appendChild(actions);
  root.appendChild(details);
  root.appendChild(small);
  root.appendChild(confirm);

  // The page has no data of its own: nothing to refresh.
  window.axionPage.render = function () {};
})();

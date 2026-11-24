(function () {
  'use strict';
  var el = ax.el, t = ax.t;
  var root = el('main');
  document.body.appendChild(root);
  var query = '';
  var latest = null;
  var searchBox = null;

  function chords(list) {
    if (!list.length) return el('span', { class: 'muted', text: t('Not set') });
    return list.map(function (c) { return el('kbd', { text: c }); });
  }

  function draw() {
    var d = latest;
    if (!d) return;
    var hadFocus = document.activeElement === searchBox;
    var q = query.toLowerCase();
    searchBox = el('input', { class: 'search', type: 'search', value: query, placeholder: t('Search shortcuts'),
      oninput: function (e) { query = e.target.value; draw(); } });
    root.textContent = '';
    root.appendChild(el('header', { class: 'top' }, el('h1', { text: t('Keyboard Shortcuts') }), searchBox,
      el('button', { class: 'btn primary', text: t('Change in Settings'), onclick: function () { ax.send({ action: 'settings' }); } })));
    var shown = 0;
    d.groups.forEach(function (g) {
      var items = g.items.filter(function (i) {
        return !q || i.name.toLowerCase().indexOf(q) >= 0 || i.chords.join(' ').toLowerCase().indexOf(q) >= 0;
      });
      if (!items.length) return;
      shown += items.length;
      root.appendChild(el('section', { class: 'card' }, el('h2', { text: g.title }),
        items.map(function (i) {
          return el('div', { class: 'row' }, el('div', { class: 'grow title', text: i.name }), el('div', null, chords(i.chords)));
        })));
    });
    if (!shown) root.appendChild(el('section', { class: 'card' }, el('div', { class: 'empty', text: t('No shortcuts match.') })));
    if (hadFocus) { searchBox.focus(); searchBox.setSelectionRange(query.length, query.length); }
  }

  window.axionPage.render = function (data) { latest = data; draw(); };
})();

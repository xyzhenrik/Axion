(function () {
  'use strict';
  var el = ax.el, t = ax.t;
  var root = el('main');
  document.body.appendChild(root);
  var latest = null;
  var query = '';
  var rawDraft = null;
  var searchBox = null;

  function draw() {
    var d = latest;
    if (!d) return;
    var hadFocus = document.activeElement === searchBox;
    var rawFocus = document.activeElement && document.activeElement.id === 'raw';
    var q = query.toLowerCase();
    searchBox = el('input', { class: 'search', type: 'search', value: query, placeholder: t('Search flags'),
      oninput: function (e) { query = e.target.value; draw(); } });

    var banner = el('div', { class: 'banner', hidden: !d.changed },
      el('div', { class: 'grow', text: t('Your changes take effect the next time Axion starts.') }),
      el('button', { class: 'btn primary', text: t('Relaunch'), onclick: function () { ax.send({ action: 'relaunch' }); } }));

    var rows = d.flags.filter(function (f) {
      return !q || f.name.toLowerCase().indexOf(q) >= 0 || f.description.toLowerCase().indexOf(q) >= 0 || f.id.indexOf(q) >= 0;
    }).map(function (f) {
      var sel = el('select', { class: 'field', onchange: function (e) { ax.send({ action: 'set', id: f.id, state: e.target.value }); } },
        ['default', 'enabled', 'disabled'].map(function (s) {
          return el('option', { value: s, text: t('flag.' + s), selected: f.state === s });
        }));
      sel.value = f.state;
      return el('div', { class: 'row' },
        el('div', { class: 'grow' },
          el('div', { class: 'title wrap-text' }, f.name, f.state !== 'default' ? el('span', { class: 'badge accent', text: t('flag.' + f.state) }) : null),
          el('div', { class: 'detail wrap-text', text: f.description }),
          el('div', { class: 'detail mono', text: '#' + f.id })),
        sel);
    });

    var raw = el('textarea', { class: 'field', id: 'raw', spellcheck: 'false', placeholder: '--enable-logging=stderr --v=1',
      oninput: function (e) { rawDraft = e.target.value; } });
    raw.value = rawDraft === null ? d.raw : rawDraft;

    root.textContent = '';
    root.appendChild(el('header', { class: 'top' }, el('h1', { text: t('Flags') }), searchBox,
      el('button', { class: 'btn', text: t('Reset all'), disabled: !d.any, onclick: function () { rawDraft = null; ax.send({ action: 'reset' }); } })));
    root.appendChild(el('p', { class: 'sub', text: t('Experimental features of the browser engine. They can slow Axion down or break pages; changes apply after a restart.') }));
    root.appendChild(banner);
    root.appendChild(el('section', { class: 'card' }, rows.length ? rows : el('div', { class: 'empty', text: t('No flags match.') })));
    root.appendChild(el('h2', { class: 'muted', text: t('Command-line switches'), style: 'font-size:12px;margin:0 4px 6px;text-transform:uppercase;letter-spacing:.06em' }));
    root.appendChild(el('section', { class: 'card' }, el('div', { class: 'row', style: 'flex-direction:column;align-items:stretch' },
      el('div', { class: 'detail wrap-text', text: t('Extra Chromium switches, separated by spaces. Switches that would weaken the sandbox, the profile or the network protection are ignored.') }),
      raw,
      d.refused.length ? el('div', { class: 'confirm', text: t('Ignored: {names}', { names: d.refused.join(', ') }) }) : null,
      el('div', { class: 'toolbar' },
        el('button', { class: 'btn primary', text: t('Save'), onclick: function () { ax.send({ action: 'raw', text: raw.value }); rawDraft = null; } })))));
    if (hadFocus) { searchBox.focus(); searchBox.setSelectionRange(query.length, query.length); }
    if (rawFocus) raw.focus();
  }

  window.axionPage.render = function (data) { latest = data; draw(); };
})();

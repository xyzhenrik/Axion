(function () {
  'use strict';
  var el = ax.el, t = ax.t;
  var root = el('main');
  document.body.appendChild(root);
  var latest = null;
  var open = {};
  var confirmRemove = null;

  function facts(pairs) {
    var dl = el('dl', { class: 'facts' });
    pairs.forEach(function (p) {
      if (p[1] === null || p[1] === undefined || (Array.isArray(p[1]) && !p[1].length)) return;
      dl.appendChild(el('dt', { text: p[0] }));
      dl.appendChild(el('dd', null, p[1]));
    });
    return dl;
  }

  function details(e) {
    var apis = e.apis.length ? e.apis.map(function (a) { return el('div', { text: a }); }) : t('None');
    var hosts = e.hosts.length ? e.hosts.map(function (h) { return el('div', { class: 'mono', text: h }); }) : t('None');
    var cmds = e.commands.map(function (c) {
      return el('div', null, el('kbd', { text: c.key || t('Not set') }), ' ' + (c.description || c.name));
    });
    return facts([
      [t('ID'), el('span', { class: 'mono', text: e.id })],
      [t('Version'), e.version],
      [t('Source'), e.store ? t('Chrome Web Store') : t('Installed from a file or folder')],
      [t('Permissions'), apis],
      [t('Site access'), el('div', null, el('div', { text: e.access }), hosts)],
      [t('Keyboard shortcuts'), cmds],
      [t('Location'), el('span', { class: 'mono', text: e.dir })],
      [t('Errors'), e.broken ? t('The extension\'s folder or manifest is missing.') : (e.enabled && !e.running ? t('Not loaded yet: relaunch Axion.') : null)]
    ]);
  }

  function draw() {
    var d = latest;
    if (!d) return;
    var rows = d.extensions.map(function (e) {
      var removing = confirmRemove === e.id;
      var isOpen = !!open[e.id];
      var head = el('div', { class: 'row' },
        el('div', { class: 'grow click', style: 'cursor:default', onclick: function () { open[e.id] = !isOpen; draw(); } },
          el('div', { class: 'title' }, e.name, ' ', el('span', { class: 'muted', text: e.version }),
            e.broken ? el('span', { class: 'badge warn', text: t('Broken') }) : null,
            e.enabled && !e.running && !e.broken ? el('span', { class: 'badge accent', text: t('Starts after relaunch') }) : null,
            e.store ? el('span', { class: 'badge', text: t('Web Store') }) : null),
          el('div', { class: 'detail', text: e.description || '' })),
        removing
          ? [el('span', { class: 'confirm', text: t('Remove "{name}"?', { name: e.name }) }),
             el('button', { class: 'btn danger fill', text: t('Remove'), onclick: function () { ax.send({ action: 'remove', id: e.id }); confirmRemove = null; } }),
             el('button', { class: 'btn', text: t('Cancel'), onclick: function () { confirmRemove = null; draw(); } })]
          : [e.options ? el('button', { class: 'btn', text: t('Options'), onclick: function () { ax.send({ action: 'options', id: e.id }); } }) : null,
             el('button', { class: 'btn', text: isOpen ? t('Hide details') : t('Details'), onclick: function () { open[e.id] = !isOpen; draw(); } }),
             el('button', { class: 'btn danger', text: t('Remove'), onclick: function () { confirmRemove = e.id; draw(); } }),
             ax.switchControl(e.enabled, function (on) { ax.send({ action: 'toggle', id: e.id, on: on }); }, t('Enabled'))]);
      return el('section', { class: 'card' }, head, isOpen ? details(e) : null);
    });

    root.textContent = '';
    root.appendChild(el('header', { class: 'top' }, el('h1', { text: t('Extensions') }),
      el('button', { class: 'btn', text: t('Load Unpacked…'), onclick: function () { ax.send({ action: 'install_folder' }); } }),
      el('button', { class: 'btn', text: t('Install from File…'), onclick: function () { ax.send({ action: 'install_package' }); } }),
      d.has_store ? el('button', { class: 'btn', text: t('Check for Updates'), disabled: d.checking, onclick: function () { ax.send({ action: 'updates' }); } }) : null,
      d.web_store ? el('button', { class: 'btn primary', text: t('Open Chrome Web Store'), onclick: function () { ax.send({ action: 'store' }); } }) : null));
    if (!d.enabled) {
      root.appendChild(el('div', { class: 'banner' }, t('Extensions are switched off in Settings.')));
    }
    root.appendChild(el('div', { class: 'banner', hidden: !d.needs_restart },
      el('div', { class: 'grow', text: t('Changes to extensions apply after Axion restarts.') }),
      el('button', { class: 'btn primary', text: t('Relaunch'), onclick: function () { ax.send({ action: 'relaunch' }); } })));
    if (d.installing) root.appendChild(el('p', { class: 'sub', text: t('Installing…') }));
    if (rows.length) rows.forEach(function (r) { root.appendChild(r); });
    else root.appendChild(el('section', { class: 'card' }, ax.emptyState('puzzle', t('No Extensions'), t('Extensions you install appear here.'))));
  }

  // Installs and updates finish in the background: ask for news now and then.
  var timer = null;
  window.axionPage.render = function (data) {
    latest = data;
    if (!timer) timer = setInterval(function () { ax.send({ action: 'load' }); }, 1500);
    draw();
  };
})();

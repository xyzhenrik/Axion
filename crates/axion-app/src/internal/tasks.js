(function () {
  'use strict';
  var el = ax.el, t = ax.t;
  var root = el('main');
  document.body.appendChild(root);
  var sort = { key: 'mem', up: false };
  var selected = null;
  var confirming = false;
  var latest = null;

  function sorted(rows) {
    var k = sort.key;
    return rows.slice().sort(function (a, b) {
      var x = a[k], y = b[k];
      if (k === 'title') { x = (x || '').toLowerCase(); y = (y || '').toLowerCase(); }
      if (x === null || x === undefined) x = -1;
      if (y === null || y === undefined) y = -1;
      var c = x < y ? -1 : x > y ? 1 : 0;
      return sort.up ? c : -c;
    });
  }

  function head(key, label, num) {
    var cls = (num ? 'num ' : '') + (sort.key === key ? 'sorted' + (sort.up ? ' up' : '') : '');
    return el('th', {
      class: cls,
      text: label,
      onclick: function () {
        if (sort.key === key) sort.up = !sort.up; else { sort.key = key; sort.up = key === 'title'; }
        draw();
      }
    });
  }

  function table(rows) {
    var body = el('tbody');
    sorted(rows).forEach(function (r) {
      var tr = el('tr', {
        class: selected === r.id ? 'row selected' : '',
        'data-id': r.id,
        onclick: function () { selected = r.id; confirming = false; draw(); },
        ondblclick: function () { if (r.view !== null && r.view !== undefined) ax.send({ action: 'activate', view: r.view }); }
      },
        el('td', { class: 'name' },
          r.title,
          r.state && r.state !== 'active' ? el('span', { class: 'badge', text: t('state.' + r.state) }) : null,
          r.shared ? el('span', { class: 'badge', text: t('state.shared') }) : null,
          r.private ? el('span', { class: 'badge accent', text: t('Private') }) : null),
        el('td', { class: 'num', text: ax.bytes(r.mem) }),
        el('td', { class: 'num', text: r.cpu === null || r.cpu === undefined ? '-' : r.cpu.toFixed(1) + ' %' }),
        el('td', { class: 'num muted', text: r.pid === null || r.pid === undefined ? '-' : r.pid }));
      body.appendChild(tr);
    });
    return el('table', { class: 'grid' },
      el('thead', null, el('tr', null, head('title', t('Task')), head('mem', t('Memory'), true),
        head('cpu', t('CPU'), true), head('pid', t('Process ID'), true))),
      body);
  }

  function draw() {
    var data = latest;
    if (!data) return;
    var rows = data.rows;
    var current = rows.filter(function (r) { return r.id === selected; })[0];
    if (!current) { selected = null; confirming = false; }
    var tabs = rows.filter(function (r) { return r.group === 'tab'; });
    var helpers = rows.filter(function (r) { return r.group !== 'tab'; });

    var end = el('button', {
      class: 'btn danger', text: t('End process'), disabled: !(current && current.killable),
      onclick: function () {
        if (!current) return;
        if (data.confirm && current.group === 'tab' && !confirming) { confirming = true; draw(); return; }
        ax.send({ action: 'end', id: current.id });
        confirming = false;
      }
    });
    var bar = el('div', { class: 'toolbar' }, end);
    if (confirming && current) {
      bar.appendChild(el('span', { class: 'confirm', text: t('End the process of "{name}"? Its page shows as crashed.', { name: current.title }) }));
      bar.appendChild(el('button', { class: 'btn danger fill', text: t('End process'), onclick: function () {
        ax.send({ action: 'end', id: current.id }); confirming = false; } }));
      bar.appendChild(el('button', { class: 'btn', text: t('Cancel'), onclick: function () { confirming = false; draw(); } }));
    }

    var notice = data.notice ? el('p', { class: 'sub', text: data.notice }) : null;
    var tabCard = el('section', { class: 'card' }, tabs.length ? table(tabs) : el('div', { class: 'empty', text: t('No tabs.') }));
    var parts = [
      el('header', { class: 'top' }, el('h1', { text: t('Task Manager') }), bar),
      el('p', { class: 'sub', text: t('Memory and CPU of every tab and process. Double-click a tab to switch to it.') }),
      notice,
      el('div', { class: 'card' }, el('div', { class: 'row' },
        el('div', { class: 'grow' }, el('div', { class: 'title', text: t('Total browser memory') }),
          el('div', { class: 'detail', text: data.total_memory ? t('Proportional memory of Axion and all its processes.') : t('Not available here.') })),
        el('div', { class: 'num title', text: ax.bytes(data.total_memory) }))),
      el('h2', { class: 'muted', text: t('Tabs'), style: 'font-size:12px;margin:0 4px 6px;text-transform:uppercase;letter-spacing:.06em' }),
      tabCard
    ];
    if (data.show_helpers) {
      parts.push(el('h2', { class: 'muted', text: t('Browser and helper processes'), style: 'font-size:12px;margin:0 4px 6px;text-transform:uppercase;letter-spacing:.06em' }));
      parts.push(el('section', { class: 'card' }, helpers.length ? table(helpers) : el('div', { class: 'empty', text: t('No processes found.') })));
    }
    root.textContent = '';
    parts.forEach(function (p) { if (p) root.appendChild(p); });
  }

  // The page is its own timer: every `load` makes the browser publish fresh numbers.
  var timer = null;
  window.axionPage.render = function (data) {
    latest = data;
    // The first reading of the processes takes a moment: look again soon.
    if (!data.rows.some(function (r) { return r.pid !== null && r.pid !== undefined; }) && !window.__quick) {
      window.__quick = setTimeout(function () { window.__quick = null; ax.send({ action: 'load' }); }, 600);
    }
    if (!timer) timer = setInterval(function () { ax.send({ action: 'load' }); }, data.refresh_ms || 2000);
    draw();
  };
})();

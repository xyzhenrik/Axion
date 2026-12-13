(function () {
  'use strict';
  var el = ax.el, t = ax.t;
  var root = el('main');
  document.body.appendChild(root);
  var folder = null; // null: all, '': the bookmarks bar, else a folder path
  var query = '';
  var editing = null; // bookmark id, or 0 for a new one
  var confirmRemove = null;
  var latest = null;
  var searchBox = null;

  function folders(items) {
    var seen = {};
    items.forEach(function (b) { if (b.folder) seen[b.folder] = (seen[b.folder] || 0) + 1; });
    return Object.keys(seen).sort(function (a, b) { return a.toLowerCase() < b.toLowerCase() ? -1 : 1; })
      .map(function (f) { return { path: f, count: seen[f] }; });
  }

  function matches(b) {
    if (folder !== null && b.folder !== folder) return false;
    if (!query) return true;
    var q = query.toLowerCase();
    return b.title.toLowerCase().indexOf(q) >= 0 || b.url.toLowerCase().indexOf(q) >= 0;
  }

  function exportHtml(items) {
    function esc(s) { return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;'); }
    var groups = {};
    items.forEach(function (b) { (groups[b.folder] = groups[b.folder] || []).push(b); });
    var out = ['<!DOCTYPE NETSCAPE-Bookmark-file-1>', '<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">',
      '<TITLE>Bookmarks</TITLE>', '<H1>Bookmarks</H1>', '<DL><p>'];
    function link(b) { out.push('    <DT><A HREF="' + esc(b.url) + '">' + esc(b.title || b.url) + '</A>'); }
    (groups[''] || []).forEach(link);
    Object.keys(groups).filter(function (f) { return f !== ''; }).sort().forEach(function (f) {
      out.push('    <DT><H3>' + esc(f) + '</H3>', '    <DL><p>');
      groups[f].forEach(link);
      out.push('    </DL><p>');
    });
    out.push('</DL><p>');
    var blob = new Blob([out.join('\n')], { type: 'text/html' });
    var a = el('a', { href: URL.createObjectURL(blob), download: 'bookmarks.html' });
    document.body.appendChild(a);
    a.click();
    a.remove();
  }

  function form(b, all) {
    var title = el('input', { class: 'field', type: 'text', value: b.title, placeholder: t('Title') });
    var url = el('input', { class: 'field', type: 'url', value: b.url, placeholder: 'https://' });
    var list = el('datalist', { id: 'folders' }, folders(all).map(function (f) { return el('option', { value: f.path }); }));
    var fold = el('input', { class: 'field', type: 'text', value: b.folder, list: 'folders', placeholder: t('Folder (empty: bookmarks bar)') });
    function save() {
      if (!url.value.trim()) { url.focus(); return; }
      ax.send({ action: b.id ? 'update' : 'add', id: b.id, title: title.value.trim(), url: url.value.trim(), folder: fold.value.trim() });
      editing = null;
    }
    [title, url, fold].forEach(function (i) { i.addEventListener('keydown', function (e) { if (e.key === 'Enter') save(); if (e.key === 'Escape') { editing = null; draw(); } }); });
    return el('div', { class: 'row', style: 'flex-wrap:wrap' },
      el('div', { class: 'grow', style: 'display:grid;gap:8px;min-width:16em' }, title, url, fold, list),
      el('div', { class: 'toolbar' },
        el('button', { class: 'btn primary', text: t('Save'), onclick: save }),
        el('button', { class: 'btn', text: t('Cancel'), onclick: function () { editing = null; draw(); } })));
  }

  function draw() {
    var data = latest;
    if (!data) return;
    var all = data.items;
    var shown = all.filter(matches);
    var fl = folders(all);
    var hadFocus = document.activeElement === searchBox;

    searchBox = el('input', { class: 'search', type: 'search', value: query, placeholder: t('Search bookmarks'),
      oninput: function (e) { query = e.target.value; draw(); } });

    function navRow(label, value, count) {
      return el('div', { class: 'row click' + (folder === value ? ' selected' : ''),
        onclick: function () { folder = value; draw(); } },
        el('span', { class: 'grow title', text: label }), el('span', { class: 'muted', text: count }));
    }
    var nav = el('nav', { class: 'card' },
      navRow(t('All bookmarks'), null, all.length),
      navRow(t('Bookmarks bar'), '', all.filter(function (b) { return !b.folder; }).length),
      fl.map(function (f) { return navRow(f.path, f.path, f.count); }));

    var rows = shown.map(function (b) {
      if (editing === b.id) return form(b, all);
      var removing = confirmRemove === b.id;
      return el('div', { class: 'row click', ondblclick: function () { ax.send({ action: 'open', url: b.url }); } },
        el('div', { class: 'grow', onclick: function (e) { ax.send({ action: 'open', url: b.url, newtab: e.ctrlKey || e.metaKey || e.button === 1 }); } },
          el('div', { class: 'title', text: b.title || b.url }),
          el('div', { class: 'detail mono', text: b.url + (b.folder ? '  •  ' + b.folder : '') })),
        removing
          ? [el('span', { class: 'confirm', text: t('Delete?') }),
             el('button', { class: 'btn danger fill', text: t('Delete'), onclick: function () { ax.send({ action: 'remove', id: b.id }); confirmRemove = null; } }),
             el('button', { class: 'btn', text: t('Cancel'), onclick: function () { confirmRemove = null; draw(); } })]
          : [el('button', { class: 'icon', title: t('Open in New Tab'), text: '↗', onclick: function () { ax.send({ action: 'open', url: b.url, newtab: true }); } }),
             el('button', { class: 'icon', title: t('Copy Link'), text: '⧉', onclick: function () { ax.send({ action: 'copy', url: b.url }); } }),
             el('button', { class: 'icon', title: t('Edit'), text: '✎', onclick: function () { editing = b.id; draw(); } }),
             el('button', { class: 'icon', title: t('Delete'), text: '✕', onclick: function () { confirmRemove = b.id; draw(); } })]);
    });
    if (editing === 0) rows.unshift(form({ id: 0, title: '', url: '', folder: folder || '' }, all));

    var list = el('section', { class: 'card' },
      rows.length ? rows : (all.length ? ax.emptyState('bookmark', t('No Results'), t('No bookmarks match.')) : ax.emptyState('bookmark', t('No Bookmarks'), t('Bookmarks you add appear here.'))));

    root.textContent = '';
    root.appendChild(el('header', { class: 'top' }, el('h1', { text: t('Bookmarks') }), searchBox,
      el('button', { class: 'btn primary', text: t('Add Bookmark'), onclick: function () { editing = 0; draw(); } }),
      el('button', { class: 'btn', text: t('Export'), disabled: !all.length, onclick: function () { exportHtml(all); } })));
    root.appendChild(el('div', { class: 'split' }, nav, list));
    if (hadFocus) { searchBox.focus(); searchBox.setSelectionRange(query.length, query.length); }
  }

  window.axionPage.render = function (data) {
    latest = data;
    if (confirmRemove !== null && !data.items.some(function (b) { return b.id === confirmRemove; })) confirmRemove = null;
    draw();
  };
})();

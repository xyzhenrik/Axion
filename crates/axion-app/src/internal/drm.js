// axion://drm/: the Widevine module and codec state from the browser (info.js renders it) plus
// what this Chromium itself says: codec support and key systems, asked live from the page.
(function () {
  'use strict';
  var el = ax.el, t = ax.t;
  var baseRender = window.axionPage.render;
  var probeBox = null;
  var running = false;

  var CODECS = [
    ['H.264 (avc1)', 'video/mp4; codecs="avc1.42E01E"'],
    ['H.264 High (avc1)', 'video/mp4; codecs="avc1.640028"'],
    ['AAC (mp4a)', 'audio/mp4; codecs="mp4a.40.2"'],
    ['H.264 + AAC', 'video/mp4; codecs="avc1.42E01E, mp4a.40.2"'],
    ['HEVC (hev1)', 'video/mp4; codecs="hev1.1.6.L93.B0"'],
    ['HEVC (hvc1)', 'video/mp4; codecs="hvc1.1.6.L93.B0"'],
    ['VP8', 'video/webm; codecs="vp8"'],
    ['VP9', 'video/webm; codecs="vp09.00.10.08"'],
    ['AV1', 'video/mp4; codecs="av01.0.05M.08"'],
    ['Opus', 'audio/webm; codecs="opus"'],
    ['Vorbis', 'audio/webm; codecs="vorbis"'],
    ['FLAC', 'audio/mp4; codecs="flac"'],
    ['MP3', 'audio/mpeg'],
    ['Dolby Digital (ac-3)', 'audio/mp4; codecs="ac-3"']
  ];

  function mseSupported(mime) {
    try { return window.MediaSource ? MediaSource.isTypeSupported(mime) : false; } catch (e) { return false; }
  }
  function canPlay(mime) {
    try { return document.createElement('video').canPlayType(mime) || ''; } catch (e) { return ''; }
  }
  function badge(ok, yes, no) {
    return { text: ok ? yes : no, tone: ok ? 'ok' : 'warn' };
  }
  function value(v) {
    return el('span', { class: 'badge ' + (v.tone || ''), text: v.text });
  }
  function section(title, rows) {
    var dl = el('dl', { class: 'facts' });
    rows.forEach(function (r) {
      dl.appendChild(el('dt', { text: r[0] }));
      dl.appendChild(el('dd', { class: r[2] ? 'mono' : '' }, typeof r[1] === 'object' ? value(r[1]) : r[1]));
    });
    return el('section', { class: 'card' }, el('h2', { text: title }), dl);
  }

  var KEY_SYSTEMS = [
    ['Widevine (SW_SECURE_CRYPTO)', 'com.widevine.alpha', 'SW_SECURE_CRYPTO', 'SW_SECURE_DECODE'],
    ['Widevine (default robustness)', 'com.widevine.alpha', '', ''],
    ['Widevine (HW_SECURE_ALL)', 'com.widevine.alpha', 'HW_SECURE_ALL', 'HW_SECURE_ALL'],
    ['Clear Key', 'org.w3.clearkey', '', ''],
    ['PlayReady', 'com.microsoft.playready', '', '']
  ];

  function keyConfig(audioRobustness, videoRobustness) {
    return [{
      initDataTypes: ['cenc', 'webm'],
      audioCapabilities: [{ contentType: 'audio/mp4; codecs="mp4a.40.2"', robustness: audioRobustness },
        { contentType: 'audio/webm; codecs="opus"', robustness: audioRobustness }],
      videoCapabilities: [{ contentType: 'video/mp4; codecs="avc1.42E01E"', robustness: videoRobustness },
        { contentType: 'video/webm; codecs="vp9"', robustness: videoRobustness }]
    }];
  }

  function probeKeySystem(entry) {
    if (!navigator.requestMediaKeySystemAccess) {
      return Promise.resolve([entry[0], { text: t('Not available') + ': no EME', tone: 'warn' }]);
    }
    return navigator.requestMediaKeySystemAccess(entry[1], keyConfig(entry[2], entry[3])).then(function (access) {
      var cfg = access.getConfiguration();
      var codecs = (cfg.videoCapabilities || []).map(function (c) { return c.contentType.split('codecs=')[1] || c.contentType; });
      return [entry[0], { text: t('Available') + (codecs.length ? ' (' + codecs.join(', ') + ')' : ''), tone: 'ok' }];
    }, function (e) {
      return [entry[0], { text: t('Not available') + ': ' + (e && e.name ? e.name : String(e)), tone: 'warn' }];
    });
  }

  function probe() {
    if (running) return;
    running = true;
    var codecRows = CODECS.map(function (c) {
      var mse = mseSupported(c[1]);
      var play = canPlay(c[1]);
      return [c[0], badge(mse || !!play, t('Supported') + (mse ? ' (MSE)' : '') + (play ? ' (' + play + ')' : ''), t('Not supported')), false];
    });
    var report = { secure: window.isSecureContext, codecs: {}, keySystems: {} };
    CODECS.forEach(function (c, i) { report.codecs[c[0]] = codecRows[i][1].text; });
    Promise.all(KEY_SYSTEMS.map(probeKeySystem)).then(function (keyRows) {
      keyRows.forEach(function (r) { report.keySystems[r[0]] = r[1].text; });
      if (probeBox) probeBox.remove();
      probeBox = el('div', {}, section(t('Key systems'), keyRows.map(function (r) { return [r[0], r[1], false]; })),
        section(t('Codecs (this Chromium)'), codecRows));
      document.querySelector('main').appendChild(probeBox);
      // The browser logs it (a capture run reads it from there).
      ax.send({ action: 'drm-result', report: JSON.stringify(report) });
      running = false;
    });
  }

  window.axionPage.render = function (d) {
    probeBox = null;
    baseRender(d);
    running = false;
    probe();
  };
})();

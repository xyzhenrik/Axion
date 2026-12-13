// Axion media bridge. Injected into every frame as it starts loading. It finds the frame's
// media elements, reports their state to the browser and carries out the browser's commands.
// Child frames report to their parent with postMessage; the top frame adds the iframe's
// offset and reports everything as one marked console message. Placeholders are filled in
// by axion-media.
(function () {
  'use strict';
  if (window.__axionMedia) return;
  var SECRET = '__AXION_SECRET__';
  // Axion's player takes over videos in fullscreen (pages keep their own controls inline).
  var OWN_FULLSCREEN = __AXION_OWN_FULLSCREEN__;
  // Sites whose own player is trusted and kept, also in fullscreen (YouTube, Twitch…).
  var TRUSTED = (function (host, sites) {
    return sites.some(function (s) { return host === s || host.slice(-s.length - 1) === '.' + s; });
  })(location.hostname, __AXION_TRUSTED__);
  if (TRUSTED) OWN_FULLSCREEN = false;
  // Sites whose media elements are calls and chats (Discord voice/video...), not media.
  // How long a paused element that left the document is still reported (ms).
  var KEEP = __AXION_KEEP__;
  var IGNORED = (function (host, sites) {
    return sites.some(function (s) { return host === s || host.slice(-s.length - 1) === '.' + s; });
  })(location.hostname, __AXION_IGNORED__);
  // Hover previews and tiles (see `isPreview`): whether they are told apart at all, and how
  // narrow (fraction of the viewport width) a controls-less, looping/autoplaying video must
  // be to count as one (0: no size rule).
  var DETECT_PREVIEWS = __AXION_DETECT_PREVIEWS__;
  var PREVIEW_MAX_WIDTH = __AXION_PREVIEW_MAX_WIDTH__;
  var HOST_IS = function (s) { return location.hostname === s || location.hostname.slice(-s.length - 1) === '.' + s; };
  var MARK = '\u0001axion:';
  var log = console.debug.bind(console);
  var isTop = window === window.top;
  var FRAME = Math.random().toString(36).slice(2, 8);
  var EVENTS = ['play', 'playing', 'pause', 'ended', 'timeupdate', 'volumechange', 'ratechange',
    'durationchange', 'seeked', 'loadedmetadata', 'emptied', 'progress', 'resize', 'waiting', 'stalled',
    'canplay', 'seeking', 'loadstart', 'error'];
  var seq = 0;
  var media = new Set();
  // Shadow roots are held weakly: sites like YouTube create thousands of them while the page
  // lives, and a strong list would keep every removed component's whole DOM alive (a leak that
  // ends in the renderer running out of memory after hours of watching).
  var shadowRefs = [];
  var WEAK = typeof WeakRef === 'function';
  var children = new Map();   // child window -> its players
  var childOf = new Map();    // player id -> child window
  var childSession = null;
  var takeover = null;        // {el, style, rootOverflow}
  var STALL_MS = 1500;        // a covered video whose clock stands still this long is not the picture
  var followTimer = 0;        // looks at the cover while a takeover is on
  var handlers = {};          // mediaSession action -> the page's handler
  var lastSent = '';
  var timer = 0;

  // Media inside shadow DOM (also closed roots) and media never put in the DOM (new Audio()).
  var attachShadow = Element.prototype.attachShadow;
  Element.prototype.attachShadow = function () {
    var root = attachShadow.apply(this, arguments);
    shadowRefs.push(WEAK ? new WeakRef(root) : root);
    return root;
  };
  // The recorder: the last resort for streams a page assembles itself with MediaSource when
  // there is no manifest or file address to download. The SourceBuffers' appended data is what
  // plays, so it is what is saved: while recording, every append is sent to the browser as
  // marked console messages (base64, in pieces). A buffer's first append (its initialisation
  // segment) is always remembered, so a recording that starts while the video plays has it.
  var recording = false;
  var recBuffers = [];
  var REC_INIT_MAX = 4 * 1024 * 1024;
  var REC_PIECE = 384 * 1024;
  function toBase64(bytes) {
    var out = '';
    for (var i = 0; i < bytes.length; i += 0x6000) {
      out += String.fromCharCode.apply(null, bytes.subarray(i, Math.min(bytes.length, i + 0x6000)));
    }
    return btoa(out);
  }
  function recEmit(info, kind, bytes) {
    for (var at = 0; at < bytes.length; at += REC_PIECE) {
      log(MARK + JSON.stringify({ t: 'rec', f: FRAME, sb: info.id, mime: info.mime,
        k: at === 0 ? kind : 'data', d: toBase64(bytes.subarray(at, Math.min(bytes.length, at + REC_PIECE))) }));
    }
  }
  function recAppend(info, data) {
    var bytes = ArrayBuffer.isView(data)
      ? new Uint8Array(data.buffer, data.byteOffset, data.byteLength)
      : new Uint8Array(data);
    var first = !info.seen;
    info.seen = true;
    if (first && bytes.length <= REC_INIT_MAX) info.init = bytes.slice();
    if (!recording) return;
    if (!info.sent) {
      info.sent = true;
      if (!first && info.init) recEmit(info, 'init', info.init);
    }
    recEmit(info, first ? 'init' : 'data', bytes);
  }
  function setRecording(on) {
    recording = !!on;
    recBuffers.forEach(function (b) { b.sent = false; });
    children.forEach(function (players, win) {
      try { win.postMessage({ s: SECRET, k: 'cmd', cmd: { id: '*', action: 'record', value: recording } }, '*'); } catch (e) {}
    });
  }
  if (window.MediaSource && window.SourceBuffer && MediaSource.prototype.addSourceBuffer) {
    var recInfo = new WeakMap();
    var addSourceBuffer = MediaSource.prototype.addSourceBuffer;
    MediaSource.prototype.addSourceBuffer = function (mime) {
      var sb = addSourceBuffer.apply(this, arguments);
      try {
        var info = { id: recBuffers.length, mime: String(mime), seen: false, sent: false, init: null };
        recBuffers.push(info);
        recInfo.set(sb, info);
      } catch (e) {}
      return sb;
    };
    var appendBuffer = SourceBuffer.prototype.appendBuffer;
    SourceBuffer.prototype.appendBuffer = function (data) {
      var info = recInfo.get(this);
      if (info) { try { recAppend(info, data); } catch (e) {} }
      return appendBuffer.apply(this, arguments);
    };
  }
  var play = HTMLMediaElement.prototype.play;
  // After Axion paused the page's media on the user's behalf, a `play()` the page itself calls
  // within this long is not carried out: sites that start their element again as soon as it
  // pauses (to "keep playing") would otherwise undo the user's pause.
  var HOLD_MS = 1500;
  var holdUntil = 0;
  var ownPlay = false;
  HTMLMediaElement.prototype.play = function () {
    register(this);
    if (!ownPlay && Date.now() < holdUntil) return Promise.resolve();
    return play.apply(this, arguments);
  };

  // The page's track handlers (previoustrack / nexttrack) tell the browser whether Previous
  // and Next work, and are what they call.
  if (window.MediaSession && MediaSession.prototype.setActionHandler) {
    var setHandler = MediaSession.prototype.setActionHandler;
    MediaSession.prototype.setActionHandler = function (action, handler) {
      handlers[action] = handler || null;
      schedule();
      return setHandler.apply(this, arguments);
    };
  }

  // A live stream's position state (`setPositionState({duration: Infinity})`), and the media
  // sources the page attached to elements (`blob:` URL -> MediaSource), for `isLive`.
  var positionLive = false;
  // What the page last said about the track's length and position (`duration`, `position`,
  // `playbackRate`, and when it said so): the element's own duration can be a chunk's (MSE/EME
  // players), the page's own state is the track.
  var positionState = null;
  if (window.MediaSession && MediaSession.prototype.setPositionState) {
    var setPosition = MediaSession.prototype.setPositionState;
    MediaSession.prototype.setPositionState = function (state) {
      positionLive = !!state && state.duration === Infinity;
      try {
        positionState = state && isFinite(state.duration) && state.duration > 0 ? {
          duration: Number(state.duration), position: Number(state.position) || 0,
          rate: state.playbackRate === undefined ? 1 : Number(state.playbackRate), at: Date.now()
        } : null;
      } catch (e) { positionState = null; }
      schedule();
      return setPosition.apply(this, arguments);
    };
  }
  var sources = new Map();
  if (window.MediaSource && URL.createObjectURL) {
    var createURL = URL.createObjectURL, revokeURL = URL.revokeObjectURL;
    URL.createObjectURL = function (obj) {
      var url = createURL.apply(this, arguments);
      try {
        if (obj instanceof MediaSource) {
          if (sources.size > 64) sources.delete(sources.keys().next().value);
          sources.set(url, WEAK ? new WeakRef(obj) : obj);
        }
      } catch (e) {}
      return url;
    };
    URL.revokeObjectURL = function (url) {
      sources.delete(url);
      return revokeURL.apply(this, arguments);
    };
  }

  var style = document.createElement('style');
  // The video that covers the page in a takeover (stylesheet rules with !important: a site's
  // own resize logic keeps setting plain inline `width`/`top`..., which replace our inline
  // declarations but never an !important rule), and the ancestors that must not trap a
  // `position:fixed` child in their own box (transform, contain, filter... make it relative).
  var COVER =
    'position:fixed!important;inset:0!important;top:0!important;left:0!important;right:0!important;bottom:0!important;' +
    'width:100vw!important;height:100vh!important;min-width:0!important;min-height:0!important;' +
    'max-width:none!important;max-height:none!important;margin:0!important;padding:0!important;border:0!important;' +
    'transform:none!important;translate:none!important;rotate:none!important;scale:none!important;' +
    'z-index:2147483647!important;background:#000!important;object-fit:contain!important;opacity:1!important';
  var FREE =
    'transform:none!important;translate:none!important;rotate:none!important;scale:none!important;' +
    'contain:none!important;content-visibility:visible!important;container-type:normal!important;' +
    'filter:none!important;backdrop-filter:none!important;perspective:none!important;will-change:auto!important;' +
    'clip-path:none!important;mask:none!important;opacity:1!important;offset-path:none!important';
  function takeoverRules(prefix) {
    return prefix + '[data-axion-takeover]{' + COVER + '}' + prefix + '[data-axion-anc]{' + FREE + '}';
  }
  // Takeover hides everything but the video: `visibility` (unlike z-index) is not trapped by
  // the site's stacking contexts, and hidden elements take no clicks.
  style.textContent =
    'html.axion-takeover,html.axion-takeover body{background:#000!important}' +
    'html.axion-takeover *{visibility:hidden!important}' +
    'html.axion-takeover [data-axion-takeover]{visibility:visible!important}' +
    takeoverRules('html.axion-takeover ') +
    'html.axion-takeover video::-webkit-media-controls{display:none!important}' +
    // A fullscreen <video> shows Axion's player, not the built-in controls.
    (OWN_FULLSCREEN ? 'video:fullscreen::-webkit-media-controls{display:none!important}' : '');
  function addStyle() {
    var root = document.head || document.documentElement;
    if (!root) return false;
    root.appendChild(style);
    return true;
  }
  if (!addStyle()) document.addEventListener('DOMContentLoaded', addStyle);

  // The live shadow roots; the ones the page let go of are dropped from the list.
  function shadowRoots() {
    var live = [], keep = [];
    for (var i = 0; i < shadowRefs.length; i++) {
      var root = WEAK ? shadowRefs[i].deref() : shadowRefs[i];
      if (!root) continue;
      keep.push(shadowRefs[i]);
      live.push(root);
    }
    // Without WeakRef, roots whose host left the document are dropped (media in them is found
    // again by `play()`).
    if (!WEAK) {
      keep = []; live = live.filter(function (r) { var ok = r.host && r.host.isConnected; if (ok) keep.push(r); return ok; });
    }
    shadowRefs = keep;
    return live;
  }

  // A call's or camera's live stream (WebRTC, getUserMedia) is not something to play, list or
  // control as media: such elements are left alone, wherever they appear.
  function isCall(el) {
    if (IGNORED) return true;
    try {
      return !!el.srcObject && typeof MediaStream !== 'undefined' && el.srcObject instanceof MediaStream;
    } catch (e) { return false; }
  }

  function register(el) {
    if (IGNORED) return;
    // The start page's live wallpaper is decoration, not media: no player, no "playing" tab,
    // no Now Playing entry, and it never keeps the tab from freezing.
    if (el.hasAttribute && el.hasAttribute('data-axion-wallpaper')) return;
    if (media.has(el)) return;
    media.add(el);
    el.__axId = FRAME + ':' + (++seq);
    // A `new Audio()` never put in the document: it is the player, and stays reported (paused
    // too) for as long as it has a source.
    el.__axDetached = !el.isConnected;
    if (el.tagName === 'VIDEO' && el.hasAttribute('controls')) el.__axNative = true;
    EVENTS.forEach(function (t) { el.addEventListener(t, schedule, true); });
    // Caption tracks the page adds later (or a <track> that loads) change the list.
    if (el.textTracks && el.textTracks.addEventListener) {
      ['addtrack', 'removetrack', 'change'].forEach(function (t) { el.textTracks.addEventListener(t, schedule); });
    }
    ['audioTracks', 'videoTracks'].forEach(function (name) {
      var list = el[name];
      if (list && list.addEventListener) ['addtrack', 'removetrack', 'change'].forEach(function (t) { list.addEventListener(t, schedule); });
    });
    schedule();
  }

  function scan() {
    [document].concat(shadowRoots()).forEach(function (root) {
      if (root.querySelectorAll) root.querySelectorAll('video,audio').forEach(register);
    });
  }

  function frames() {
    var out = [];
    [document].concat(shadowRoots()).forEach(function (root) {
      if (root.querySelectorAll) root.querySelectorAll('iframe,frame').forEach(function (f) { out.push(f); });
    });
    return out;
  }
  function frameOf(win) {
    var all = frames();
    for (var i = 0; i < all.length; i++) if (all[i].contentWindow === win) return all[i];
    return null;
  }

  // A live stream: an endless duration, or (in Axion's own media view) a live HLS playlist,
  // whose duration hls.js otherwise reports as the length of the window it holds.
  function isLive(el) {
    if (el.duration === Infinity) return true;
    try {
      var h = window.__axionHls;
      if (h && h.media === el && h.levels && h.levels[h.currentLevel] && h.levels[h.currentLevel].details) {
        return !!h.levels[h.currentLevel].details.live;
      }
    } catch (e) {}
    try { return siteLive(el); } catch (e) { return false; }
  }

  // Live streams whose element reports a finite duration: YouTube's DVR streams, Twitch's
  // live indicator, MSE sources whose duration is endless, a position state without an end,
  // and a seekable window that slides along while playing.
  function visible(node) { return !!node && getComputedStyle(node).display !== 'none'; }
  function siteLive(el) {
    if (el.tagName !== 'VIDEO' && el.tagName !== 'AUDIO') return false;
    if (HOST_IS('youtube.com')) {
      var yt = el.closest('.html5-video-player');
      if (yt) {
        // An ad in front of a stream (finite, and nothing to go live on) is not the stream.
        if (yt.classList.contains('ad-showing')) return false;
        var data = typeof yt.getVideoData === 'function' ? yt.getVideoData() : null;
        if (data && data.isLive) return true;
        if (yt.classList.contains('ytp-live') || visible(yt.querySelector('.ytp-live-badge'))) return true;
        if (data) return false;
      }
    }
    if (HOST_IS('twitch.tv')) {
      var tw = el.closest('[data-a-target="video-player"],.video-player');
      if (tw && visible(tw.querySelector('.live-indicator-container,[data-a-target="player-overlay-live-indicator"]'))) return true;
    }
    if (positionLive && !el.paused) return true;
    var src = el.currentSrc || el.src;
    var ref = src && sources.get(src);
    var ms = ref && (WEAK ? ref.deref() : ref);
    if (ms && ms.duration === Infinity) return true;
    // The seekable window of a finite-duration stream moves while it plays: its start
    // creeps up (a recording's stays put).
    if (isFinite(el.duration) && el.seekable && el.seekable.length) {
      var start = el.seekable.start(0), w = el.__axWindow;
      if (!w || w.src !== src) w = el.__axWindow = { src: src, start: start, at: Date.now(), live: false };
      else if (!w.live && !el.paused && start - w.start > 5 && Date.now() - w.at > 3000 &&
        el.seekable.end(el.seekable.length - 1) > el.duration - 30) w.live = true;
      return w.live;
    }
    return false;
  }

  // Hover previews and autoplaying tiles (YouTube's home page and result grids, Twitch's
  // directory): they are not what the Now Playing card, the desktop's media controls or the
  // "playing" mark of a tab are about. Told apart by where they sit (known preview
  // containers, YouTube's pages other than the player's), by being small controls-less
  // looping/autoplaying tiles, and (without a media session) by being muted without controls.
  // Never one that Axion's own view plays, one the user touched through Axion's controls,
  // and for the loose rules one that was heard (audible and playing). Real playback is kept:
  // the player of a watch page, Shorts, YouTube's miniplayer.
  var PREVIEW_PLACES = 'ytd-video-preview,#inline-preview-player,ytd-thumbnail,ytd-rich-item-renderer,' +
    'ytd-grid-video-renderer,ytd-compact-video-renderer,ytd-playlist-thumbnail,ytd-moving-thumbnail-renderer,' +
    'ytd-playlist-video-renderer,ytd-video-renderer,[data-preview],.ytp-preview,' +
    '[data-a-target="video-preview"],[data-test-selector="video-preview"],[data-a-target="preview-card-image-link"],' +
    '[data-a-target="preview-card"],[class*="video-preview" i],[class*="videopreview" i],[class*="preview-card" i],' +
    '[class*="hover-preview" i],[class*="autoplay-tile" i]';
  var REAL_PLAYERS = 'ytd-reel-video-renderer,ytd-shorts,ytd-miniplayer,ytd-watch-flexy,ytd-watch-grid,[data-axion-takeover]';
  // `closest` across shadow roots.
  function closestDeep(el, selector) {
    for (var n = el; n; ) {
      var found = n.closest && n.closest(selector);
      if (found) return found;
      var root = n.getRootNode && n.getRootNode();
      n = root && root.host;
    }
    return null;
  }
  function isPreview(el) {
    if (!DETECT_PREVIEWS || location.protocol === 'axion:' || el.__axTouched) return false;
    // The page's main player never sits inside a thumbnail or list item, so this holds even
    // for a preview that was unmuted or that the page gave a media session.
    if (closestDeep(el, PREVIEW_PLACES)) return true;
    if ((HOST_IS('youtube.com') && !HOST_IS('music.youtube.com')) && !closestDeep(el, REAL_PLAYERS) &&
      !/^\/(watch|shorts|live|embed|clip)(\/|$)/.test(location.pathname)) return true;
    if (!el.muted && !el.paused && el.volume > 0) el.__axOwn = true;
    if (el.__axOwn) return false;
    var meta = navigator.mediaSession && navigator.mediaSession.metadata;
    if (!!el.muted && !meta && !el.controls) return true;
    if (el.controls) return false;
    // A muted, looping or autoplaying inline tile inside a link (a card).
    if (el.muted && (el.loop || el.autoplay) && el.hasAttribute('playsinline') && el.closest('a[href]')) return true;
    // Any muted controls-less video inside a link is a card's moving thumbnail, not a player.
    if (el.muted && !el.controls && closestDeep(el, 'a[href]')) return true;
    // A small controls-less video that loops or autoplays, whatever the page's media session.
    if (PREVIEW_MAX_WIDTH > 0 && el.tagName === 'VIDEO' && !meta && (el.loop || el.autoplay) && !document.fullscreenElement) {
      var r = el.getBoundingClientRect();
      if (r.width > 0 && r.width < PREVIEW_MAX_WIDTH * window.innerWidth) return true;
    }
    return false;
  }

  // Captions. Chromium draws a video's text track cues inside its built-in controls, which
  // Axion's fullscreen player hides, and a takeover hides the page's own caption overlays. So
  // while Axion's player is up (`ownCaptions`) the cues are read here and drawn by the browser.
  function ownCaptions(el) {
    if (TRUSTED || !OWN_FULLSCREEN) return false;
    if (takeover && takeover.el === el) return true;
    var fs = document.fullscreenElement;
    return !!fs && (fs === el || fs.contains(el));
  }
  function watchTrack(t) {
    if (t.__axWatched) return;
    t.__axWatched = true;
    try { t.addEventListener('cuechange', schedule); } catch (e) {}
  }
  var ENTITIES = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ', lrm: '', rlm: '' };
  function plainText(text) {
    return String(text || '')
      .replace(/<[^>]*>/g, '')
      .replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);/gi, function (m, e) {
        if (e[0] === '#') {
          var n = e[1] === 'x' || e[1] === 'X' ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10);
          return n > 0 && n < 0x110000 ? String.fromCodePoint(n) : '';
        }
        var v = ENTITIES[e.toLowerCase()];
        return v === undefined ? m : v;
      });
  }
  function cueText(track) {
    var out = [];
    try {
      var active = track.activeCues;
      if (!active) return '';
      for (var i = 0; i < active.length; i++) {
        var txt = plainText(active[i].text).replace(/\r/g, '').trim();
        if (txt) out.push(txt);
      }
    } catch (e) {}
    return out.join('\n');
  }
  // Captions a site draws itself in the page (video.js, JW Player, Plyr, Shaka, ...): the text
  // of its overlay, which the takeover would hide.
  var CAPTION_DOM = '.vjs-text-track-display,.jw-captions,.plyr__captions,.shaka-text-container,' +
    '.mejs__captions-layer,.ytp-caption-window-container,.player-captions-container,[data-captions-container]';
  function domCaption() {
    try {
      var out = [];
      document.querySelectorAll(CAPTION_DOM).forEach(function (box) {
        var found = false;
        box.querySelectorAll('*').forEach(function (n) {
          if (n.children.length) return;
          var t = (n.textContent || '').trim();
          if (t) { out.push(t); found = true; }
        });
        var own = (box.textContent || '').trim();
        if (!found && own) out.push(own);
      });
      return out.join('\n');
    } catch (e) { return ''; }
  }
  // Leaving Axion's player: what Axion hid is shown natively again.
  function restoreTracks(el) {
    if (!el.textTracks) return;
    for (var j = 0; j < el.textTracks.length; j++) {
      var t = el.textTracks[j];
      if (t.__axCap) { t.__axCap = false; if (t.mode === 'hidden') t.mode = 'showing'; }
    }
  }

  // The page's own player API, for a media element, where the page has one. A site player keeps
  // its own volume / speed / quality state and re-applies it to the <video> (on the next event, the
  // next play), so setting the element alone is undone and the site's own slider disagrees: the
  // change has to go through the player. Every adapter method is optional and may throw (the
  // page's API changes); callers go through `tryCall`. Plain <video> elements have no adapter and
  // fall back on the element's own properties (volume, playbackRate, textTracks, audioTracks).
  var YT_QUALITY = { highres: '4320p', hd2880: '2880p', hd2160: '2160p', hd1440: '1440p', hd1080: '1080p',
    hd720: '720p', large: '480p', medium: '360p', small: '240p', tiny: '144p' };
  function tryCall(fn, fallback) { try { return fn(); } catch (e) { return fallback; } }
  function audioTrackList(list, name) {
    if (!list || !list.length || list.length < 2) return null;
    var labels = [], index = 0;
    for (var i = 0; i < list.length; i++) {
      var t = list[i];
      labels.push(name ? name(t, i) : (t.label || t.language || ('Track ' + (i + 1))));
      if (t.enabled) index = i;
    }
    return { labels: labels, index: index };
  }
  // YouTube's caption tracks. The captions module must be loaded before `getOption` lists
  // anything, and the player may not be ready yet (the list is empty): `loadModule` is asked
  // again (at most every 1.5 s) until tracks show up. The player response's own track list is
  // the fallback while the module has not answered.
  function ytTracklist(yt) {
    var list = tryCall(function () { return yt.getOption('captions', 'tracklist', { includeAsr: true }); }, null);
    if (!list || !list.length) list = tryCall(function () { return yt.getOption('captions', 'tracklist'); }, null);
    if (list && list.length) return list;
    var now = Date.now();
    if (yt.loadModule && (!yt.__axCc || now - yt.__axCc > 1500)) {
      yt.__axCc = now;
      tryCall(function () { yt.loadModule('captions'); });
    }
    var response = tryCall(function () { return yt.getPlayerResponse(); }, null) || window.ytInitialPlayerResponse;
    var tracks = tryCall(function () { return response.captions.playerCaptionsTracklistRenderer.captionTracks; }, null);
    return (tracks || []).map(function (t) {
      var n = t.name || {};
      return { languageCode: t.languageCode, vss_id: t.vssId, kind: t.kind,
        displayName: n.simpleText || (n.runs && n.runs.map(function (r) { return r.text; }).join('')) || t.languageCode };
    });
  }
  function ytApi(yt) {
    var levels = function () {
      var l = yt.getAvailableQualityLevels ? yt.getAvailableQualityLevels() : null;
      if (!l || !l.length) return null;
      return ['auto'].concat(l.filter(function (q) { return q !== 'auto' && q !== 'unknown'; }));
    };
    var tracks = function () { return yt.getAvailableAudioTracks ? yt.getAvailableAudioTracks() : null; };
    return {
      name: 'youtube',
      volume: function () { return [yt.getVolume() / 100, !!yt.isMuted()]; },
      setVolume: function (v) { yt.setVolume(Math.round(v * 100)); },
      setMuted: function (m) { if (m) yt.mute(); else yt.unMute(); },
      rates: function () { return yt.getAvailablePlaybackRates ? yt.getAvailablePlaybackRates() : []; },
      setRate: function (r) { yt.setPlaybackRate(r); },
      qualities: function () {
        var ids = levels();
        if (!ids || ids.length < 2) return null;
        var chosen = yt.__axQuality || 'auto';
        return { labels: ids.map(function (q) { return q === 'auto' ? 'Auto' : (YT_QUALITY[q] || q); }),
          index: Math.max(0, ids.indexOf(chosen)) };
      },
      setQuality: function (i) {
        var ids = levels();
        var q = ids && ids[i];
        if (!q) return;
        yt.__axQuality = q;
        // `auto` hands the choice back to the player; a level is pinned as a one-level range.
        if (q === 'auto') { tryCall(function () { yt.setPlaybackQualityRange('auto', 'auto'); }); }
        else tryCall(function () { yt.setPlaybackQualityRange(q, q); });
        tryCall(function () { yt.setPlaybackQuality(q); });
      },
      captions: function () {
        var list = ytTracklist(yt);
        if (!list.length) return null;
        var cur = tryCall(function () { return yt.getOption('captions', 'track'); }, null);
        var index = -1;
        for (var i = 0; i < list.length; i++) {
          if (cur && cur.languageCode && list[i].languageCode === cur.languageCode &&
            (!cur.vss_id || !list[i].vss_id || cur.vss_id === list[i].vss_id)) index = i;
        }
        return { labels: list.map(function (t) { return t.displayName || t.languageName || t.languageCode; }),
          index: index };
      },
      setCaption: function (i) {
        var list = ytTracklist(yt);
        if (i < 0 || !list[i]) {
          yt.setOption('captions', 'track', {});
          var still = tryCall(function () { return yt.getOption('captions', 'track'); }, null);
          if (still && still.languageCode && yt.toggleSubtitles) tryCall(function () { yt.toggleSubtitles(); });
        } else {
          tryCall(function () { yt.loadModule('captions'); });
          yt.setOption('captions', 'track', list[i]);
        }
      },
      audio: function () {
        var l = tracks();
        if (!l || l.length < 2) return null;
        var cur = yt.getAudioTrack && yt.getAudioTrack();
        var index = 0;
        var labels = l.map(function (t, i) {
          if (cur && (cur === t || (cur.id && cur.id === t.id))) index = i;
          var info = t.getLanguageInfo && t.getLanguageInfo();
          return (info && (info.getName ? info.getName() : info.name)) || t.name || t.id || ('Track ' + (i + 1));
        });
        return { labels: labels, index: index };
      },
      setAudio: function (i) { var l = tracks(); if (l && l[i]) yt.setAudioTrack(l[i]); }
    };
  }
  function jwApi(jw) {
    return {
      name: 'jwplayer',
      volume: function () { return [jw.getVolume() / 100, !!jw.getMute()]; },
      setVolume: function (v) { jw.setVolume(Math.round(v * 100)); },
      setMuted: function (m) { jw.setMute(m); },
      setRate: function (r) { if (jw.setPlaybackRate) jw.setPlaybackRate(r); },
      qualities: function () {
        var l = jw.getQualityLevels && jw.getQualityLevels();
        if (!l || l.length < 2) return null;
        return { labels: l.map(function (q) { return q.label; }), index: Math.max(0, jw.getCurrentQuality()) };
      },
      setQuality: function (i) { jw.setCurrentQuality(i); },
      captions: function () {
        // JW Player lists "Off" first; Axion's list leaves it out.
        var l = jw.getCaptionsList && jw.getCaptionsList();
        if (!l || l.length < 2) return null;
        return { labels: l.slice(1).map(function (c) { return c.label; }), index: jw.getCurrentCaptions() - 1 };
      },
      setCaption: function (i) { jw.setCurrentCaptions(i + 1); },
      audio: function () {
        var l = jw.getAudioTracks && jw.getAudioTracks();
        if (!l || l.length < 2) return null;
        return { labels: l.map(function (t) { return t.name || t.language || t.label; }),
          index: Math.max(0, jw.getCurrentAudioTrack()) };
      },
      setAudio: function (i) { jw.setCurrentAudioTrack(i); }
    };
  }
  function vjsApi(p) {
    return {
      name: 'videojs',
      volume: function () { return [p.volume(), !!p.muted()]; },
      setVolume: function (v) { p.volume(v); },
      setMuted: function (m) { p.muted(m); },
      rates: function () { return p.playbackRates ? p.playbackRates() : []; },
      setRate: function (r) { p.playbackRate(r); },
      audio: function () { return audioTrackList(p.audioTracks && p.audioTracks()); },
      setAudio: function (i) { var l = p.audioTracks(); if (l && l[i]) l[i].enabled = true; }
    };
  }
  function hlsApi(h) {
    return {
      name: 'hls.js',
      qualities: function () {
        var l = h.levels;
        if (!l || l.length < 2) return null;
        var labels = ['Auto'].concat(l.map(function (v) {
          return v.height ? v.height + 'p' : Math.round((v.bitrate || 0) / 1000) + ' kbps';
        }));
        return { labels: labels, index: h.autoLevelEnabled ? 0 : h.currentLevel + 1 };
      },
      setQuality: function (i) { h.currentLevel = i - 1; },
      audio: function () {
        var l = h.audioTracks;
        if (!l || l.length < 2) return null;
        return { labels: l.map(function (t, i) { return t.name || t.lang || ('Track ' + (i + 1)); }), index: h.audioTrack };
      },
      setAudio: function (i) { h.audioTrack = i; }
    };
  }
  // ---- Generic, site-independent sources of quality levels and audio tracks ----
  // None of these depends on the page's address: a player library's instance (hls.js, dash.js,
  // Shaka, video.js, Plyr) found by hooking the library when it loads, by its element, or by
  // looking for its shape among the page's globals; the media element's own `videoTracks` /
  // `audioTracks`; or several `<source>` children that differ in resolution. An entry is
  // reported only when the source lists more than one choice (see `choose`).
  function looks(o, k) { return !!o && (typeof o === 'object' || typeof o === 'function') && typeof o[k] === 'function'; }
  function langName(code) {
    return tryCall(function () { return new Intl.DisplayNames([navigator.language || 'en'], { type: 'language' }).of(code) || code; }, code);
  }
  function bitrateLabel(v) {
    if (v.height) return v.height + 'p';
    var b = v.bitrate || v.bandwidth || 0;
    return Math.round((b > 10000 ? b / 1000 : b)) + ' kbps';
  }
  function dashApi(p) {
    var auto = function (on) { p.updateSettings({ streaming: { abr: { autoSwitchBitrate: { video: on } } } }); };
    return {
      name: 'dash.js',
      qualities: function () {
        var l = p.getBitrateInfoListFor('video');
        if (!l || l.length < 2) return null;
        var on = tryCall(function () { return p.getSettings().streaming.abr.autoSwitchBitrate.video; }, true);
        return { labels: ['Auto'].concat(l.map(bitrateLabel)), index: on ? 0 : p.getQualityFor('video') + 1 };
      },
      setQuality: function (i) { if (i === 0) auto(true); else { auto(false); p.setQualityFor('video', i - 1); } },
      audio: function () {
        var l = p.getTracksFor('audio');
        if (!l || l.length < 2) return null;
        var cur = p.getCurrentTrackFor('audio'), index = 0;
        var labels = l.map(function (t, i) {
          if (cur && (t === cur || (t.id === cur.id && t.index === cur.index))) index = i;
          var lab = t.labels && t.labels[0];
          return (lab && (lab.text || lab)) || (t.lang && langName(t.lang)) || ('Track ' + (i + 1));
        });
        return { labels: labels, index: index };
      },
      setAudio: function (i) { p.setCurrentTrack(p.getTracksFor('audio')[i]); }
    };
  }
  function shakaApi(p) {
    var active = function () { var t = p.getVariantTracks(); for (var i = 0; i < t.length; i++) if (t[i].active) return t[i]; return null; };
    // One entry per resolution of the playing language, tallest first.
    var levels = function () {
      var cur = active(), seen = {}, out = [];
      p.getVariantTracks().forEach(function (t) {
        if (cur && t.language !== cur.language) return;
        var key = t.height || t.bandwidth;
        if (!seen[key] || seen[key].bandwidth < t.bandwidth) seen[key] = t;
      });
      Object.keys(seen).forEach(function (k) { out.push(seen[k]); });
      return out.sort(function (a, b) { return (b.height || 0) - (a.height || 0) || b.bandwidth - a.bandwidth; });
    };
    return {
      name: 'shaka',
      qualities: function () {
        var l = levels();
        if (l.length < 2) return null;
        var on = tryCall(function () { return p.getConfiguration().abr.enabled; }, true), cur = active(), index = 0;
        if (!on && cur) l.forEach(function (t, i) { if ((t.height || t.bandwidth) === (cur.height || cur.bandwidth)) index = i + 1; });
        return { labels: ['Auto'].concat(l.map(bitrateLabel)), index: index };
      },
      setQuality: function (i) {
        if (i === 0) { p.configure({ abr: { enabled: true } }); return; }
        p.configure({ abr: { enabled: false } });
        p.selectVariantTrack(levels()[i - 1], true);
      },
      audio: function () {
        var l = p.getAudioLanguagesAndRoles ? p.getAudioLanguagesAndRoles() : null;
        if (!l || l.length < 2) return null;
        var cur = active(), index = 0;
        var labels = l.map(function (t, i) {
          if (cur && t.language === cur.language) index = i;
          return langName(t.language) + (t.role ? ' (' + t.role + ')' : '');
        });
        return { labels: labels, index: index };
      },
      setAudio: function (i) { var t = p.getAudioLanguagesAndRoles()[i]; p.selectAudioLanguage(t.language, t.role); }
    };
  }
  function plyrApi(pl) {
    var options = function () {
      var q = (pl.options && pl.options.quality) || (pl.config && pl.config.quality && pl.config.quality.options);
      return Array.isArray(q) ? q : [];
    };
    return {
      name: 'plyr',
      qualities: function () {
        var o = options();
        if (o.length < 2) return null;
        return { labels: o.map(function (q) { return /^\d+$/.test(String(q)) ? q + 'p' : q; }), index: Math.max(0, o.indexOf(pl.quality)) };
      },
      setQuality: function (i) { pl.quality = options()[i]; }
    };
  }
  function vjsQualityApi(p) {
    var levels = function () { var q = p.qualityLevels && p.qualityLevels(); return q && q.length > 1 ? q : null; };
    return {
      name: 'videojs-quality',
      qualities: function () {
        var q = levels();
        if (!q) return null;
        var labels = ['Auto'], enabled = 0, first = 0;
        for (var i = 0; i < q.length; i++) {
          labels.push(bitrateLabel(q[i]));
          if (q[i].enabled) { if (!enabled) first = i + 1; enabled++; }
        }
        return { labels: labels, index: enabled === q.length ? 0 : first };
      },
      setQuality: function (i) { var q = levels(); for (var k = 0; k < q.length; k++) q[k].enabled = i === 0 || k === i - 1; }
    };
  }
  // The element's own video tracks (a browser that supports them, or a page that fills them).
  function trackListApi(el) {
    var list = function (name) { var l = el[name]; return l && l.length > 1 ? l : null; };
    var labelOf = function (t, i) { return t.label || (t.language && langName(t.language)) || ('Track ' + (i + 1)); };
    return {
      name: 'tracks',
      qualities: function () {
        var l = list('videoTracks');
        if (!l) return null;
        var labels = [], index = 0;
        for (var i = 0; i < l.length; i++) { labels.push(labelOf(l[i], i)); if (l[i].selected) index = i; }
        return { labels: labels, index: index };
      },
      setQuality: function (i) { var l = el.videoTracks; for (var k = 0; k < l.length; k++) l[k].selected = k === i; }
    };
  }
  // Several <source> children that differ in resolution (`size`, `res`, `label`, `data-res`...):
  // the picker swaps the source and carries the position and play state over.
  function sourceLabel(s) {
    var v = null;
    ['data-res', 'res', 'size', 'data-quality', 'data-height', 'data-label', 'label', 'title'].some(function (a) {
      v = s.getAttribute(a);
      return !!v;
    });
    if (!v) return null;
    v = String(v).trim();
    return /^\d{3,4}$/.test(v) ? v + 'p' : v;
  }
  function sourcesApi(el) {
    var list = function () {
      var out = [], seen = {};
      Array.prototype.forEach.call(el.children || [], function (s) {
        if (s.tagName === 'SOURCE' && s.src && sourceLabel(s)) { out.push(s); seen[sourceLabel(s)] = 1; }
      });
      return Object.keys(seen).length > 1 ? out : null;
    };
    return {
      name: 'sources',
      qualities: function () {
        var l = list();
        if (!l) return null;
        var index = 0;
        l.forEach(function (s, i) { if (s.src === el.currentSrc || s.src === el.src) index = i; });
        return { labels: l.map(sourceLabel), index: index };
      },
      setQuality: function (i) {
        var s = list()[i], t = el.currentTime, playing = !el.paused, rate = el.playbackRate;
        el.addEventListener('loadedmetadata', function restore() {
          el.removeEventListener('loadedmetadata', restore);
          try { el.currentTime = t; el.playbackRate = rate; } catch (e) {}
          if (playing) { ownPlay = true; try { el.play(); } catch (e) {} ownPlay = false; }
        });
        el.src = s.src;
        el.load();
      }
    };
  }
  // Library instances: registered by the hooks below, else found among the page's globals.
  var globalLibs = [];
  function findGlobals() {
    var found = [];
    tryCall(function () {
      Object.keys(window).forEach(function (k) {
        var v = tryCall(function () { return window[k]; }, null);
        if (!v || typeof v !== 'object') return;
        if ((looks(v, 'attachMedia') && 'levels' in v) || looks(v, 'getBitrateInfoListFor') ||
            looks(v, 'getVariantTracks')) found.push(v);
      });
    });
    globalLibs = found;
  }
  function libInstances(el) {
    var out = [];
    ['__axHls', '__axDash', '__axShaka'].forEach(function (k) { if (el[k]) out.push(el[k]); });
    if (window.__axionHls && window.__axionHls.media === el) out.push(window.__axionHls);
    globalLibs.forEach(function (v) { if (out.indexOf(v) < 0) out.push(v); });
    return out;
  }
  function libApis(el) {
    var apis = [];
    libInstances(el).forEach(function (v) {
      tryCall(function () {
        if (looks(v, 'attachMedia') && 'levels' in v) { if (v.media === el) apis.push(hlsApi(v)); }
        else if (looks(v, 'getBitrateInfoListFor')) { if (!v.getVideoElement || v.getVideoElement() === el) apis.push(dashApi(v)); }
        else if (looks(v, 'getVariantTracks')) { if (!v.getMediaElement || v.getMediaElement() === el) apis.push(shakaApi(v)); }
      });
    });
    if (el.plyr && typeof el.plyr === 'object') apis.push(plyrApi(el.plyr));
    var vjs = closestDeep(el, '.video-js');
    if (vjs && vjs.player && vjs.player.qualityLevels) apis.push(vjsQualityApi(vjs.player));
    return apis;
  }

  // A player the page keeps on the element or one of its containers (`el.player`,
  // `container.__player`, an xgplayer's `definitionList`...), found by shape among their own
  // properties: players bundled out of sight (TikTok's) are not on `window`.
  function xgApi(p) {
    var list = function () { var l = p.definitionList; return Array.isArray(l) && l.length > 1 ? l : null; };
    var nameOf = function (d) { return String(d.name || d.definition || d.text || d.url || '').trim(); };
    return {
      name: 'definition-list',
      qualities: function () {
        var l = list();
        if (!l) return null;
        var cur = p.curDefinition || p.currentDefinition, index = 0;
        l.forEach(function (d, i) { if (cur && (cur === d || (cur.definition && cur.definition === d.definition) || (cur.name && cur.name === d.name))) index = i; });
        return { labels: l.map(nameOf), index: index };
      },
      setQuality: function (i) {
        var l = list(), d = l && l[i];
        if (!d) return;
        if (typeof p.changeDefinition === 'function') p.changeDefinition(d);
        else if (typeof p.switchURL === 'function') p.switchURL(d.url);
      }
    };
  }
  function expandoPlayers(el) {
    var now = Date.now();
    if (el.__axExp && now - el.__axExp.at < 1500) return el.__axExp.apis;
    var apis = expandoScan(el);
    el.__axExp = { at: now, apis: apis };
    return apis;
  }
  function expandoScan(el) {
    var out = [];
    var seen = new Set();
    var n = el;
    for (var depth = 0; n && depth < 8; depth++, n = n.parentNode || (n.host || null)) {
      tryCall(function () {
        Object.keys(n).forEach(function (k) {
          var v = n[k];
          if (!v || typeof v !== 'object' || seen.has(v) || k.indexOf('__react') === 0) return;
          seen.add(v);
          if (looks(v, 'attachMedia') && 'levels' in v) { if (v.media === el) out.push(hlsApi(v)); }
          else if (looks(v, 'getBitrateInfoListFor')) out.push(dashApi(v));
          else if (looks(v, 'getVariantTracks')) out.push(shakaApi(v));
          else if (Array.isArray(v.definitionList)) out.push(xgApi(v));
          // One level down: `{player: {...}}`, `{hls: Hls}`.
          else Object.keys(v).slice(0, 40).forEach(function (k2) {
            var w = tryCall(function () { return v[k2]; }, null);
            if (!w || typeof w !== 'object' || seen.has(w)) return;
            seen.add(w);
            if (looks(w, 'attachMedia') && 'levels' in w) { if (w.media === el) out.push(hlsApi(w)); }
            else if (looks(w, 'getBitrateInfoListFor')) out.push(dashApi(w));
            else if (looks(w, 'getVariantTracks')) out.push(shakaApi(w));
            else if (Array.isArray(w.definitionList)) out.push(xgApi(w));
          });
        });
      });
    }
    return out;
  }
  // The page's own quality menu, as a last resort (a player whose library cannot be reached):
  // an open or always-present list of items that read like quality names (`720p`, `HD`, `Auto`,
  // `Origin`...) inside a container called quality / resolution / definition / clarity near the
  // video. Choosing an item clicks it, as the user would.
  var QUALITY_NAME = /^(auto|automatic|original|origin|source|native|ultra( hd)?|uhd|fhd|qhd|hd|sd|ld|full hd|high|medium|low|standard|smooth|\d{3,4}\s*p(\s*\d{2,3})?(\s*hd)?|\d{3,4}\s*hd|[248]k|1080|720|480|360|240|144)$/i;
  var QUALITY_BOX = '[class*="quality" i],[class*="resolution" i],[class*="definition" i],[class*="clarity" i],' +
    '[class*="bitrate" i],[data-e2e*="quality" i],[data-e2e*="resolution" i],[data-testid*="quality" i],' +
    '[data-testid*="resolution" i],[aria-label*="quality" i],[role="menu"],[role="listbox"]';
  var CHOSEN = /(^|[\s_-])(active|selected|current|checked|chosen|on)($|[\s_-])/i;
  function menuItemOf(leaf, box) {
    var n = leaf;
    while (n.parentElement && n.parentElement !== box && n.parentElement.children.length === 1) n = n.parentElement;
    return n;
  }
  function isChosen(item) {
    for (var n = item, i = 0; n && i < 4; n = n.parentElement, i++) {
      var a = n.getAttribute && (n.getAttribute('aria-selected') || n.getAttribute('aria-checked') || n.getAttribute('data-selected'));
      if (a === 'true') return true;
      if (a === 'false') return false;
      if (typeof n.className === 'string' && CHOSEN.test(n.className)) return true;
    }
    return false;
  }
  function domQualityApi(el) {
    var scan = function () {
      var now = Date.now();
      if (el.__axDomQ && now - el.__axDomQ.at < 1000) return el.__axDomQ.items;
      var items = null;
      var n = el.parentElement;
      for (var up = 0; n && up < 8 && !items; up++, n = n.parentElement) {
        var boxes = n.querySelectorAll(QUALITY_BOX);
        for (var b = 0; b < boxes.length && !items; b++) {
          var box = boxes[b], found = [], names = {};
          var leaves = box.querySelectorAll('*');
          for (var k = 0; k < leaves.length && found.length < 12; k++) {
            var leaf = leaves[k];
            if (leaf.children.length) continue;
            var text = (leaf.textContent || '').replace(/\s+/g, ' ').trim();
            if (text.length > 16 || !QUALITY_NAME.test(text) || names[text.toLowerCase()]) continue;
            names[text.toLowerCase()] = 1;
            found.push({ label: text, item: menuItemOf(leaf, box) });
          }
          if (found.length > 1) items = found;
        }
      }
      el.__axDomQ = { at: now, items: items };
      return items;
    };
    return {
      name: 'page-menu',
      qualities: function () {
        var l = scan();
        if (!l) return null;
        var index = 0;
        l.forEach(function (q, i) { if (isChosen(q.item)) index = i; });
        return { labels: l.map(function (q) { return q.label; }), index: index };
      },
      setQuality: function (i) {
        var l = scan(), q = l && l[i];
        if (!q) return;
        q.item.click();
        el.__axDomQ = null;
      }
    };
  }

  function extraApis(el) {
    return libApis(el).concat(tryCall(function () { return expandoPlayers(el); }, []), [trackListApi(el), sourcesApi(el), domQualityApi(el)]);
  }
  // The first source that lists `kind` ('qualities' or 'audio') with more than one choice.
  function choose(el, api, kind) {
    var chain = (api ? [api] : []).concat(extraApis(el));
    for (var i = 0; i < chain.length; i++) {
      var a = chain[i], list = a[kind] ? tryCall(a[kind], null) : null;
      if (list && list.labels && list.labels.length > 1) return { list: list, api: a };
    }
    return null;
  }
  // Hooks: a player library's global is patched when it appears, so the instance that attaches to
  // an element is remembered on it. Modules bundled out of sight are found by `findGlobals` or
  // not at all (their element's own tracks and sources still count).
  function hookGlobal(name, patch) {
    tryCall(function () {
      var done = false, stored = window[name];
      var run = function () { if (!done && stored) { tryCall(function () { done = patch(stored) !== false; }); } };
      var d = Object.getOwnPropertyDescriptor(window, name);
      if ((d && d.configurable === false) || stored !== undefined) { run(); return; }
      Object.defineProperty(window, name, { configurable: true, enumerable: true,
        get: function () { return stored; },
        set: function (v) { stored = v; done = false; run(); } });
    });
  }
  function patchLibs() {
    hookGlobal('Hls', function (H) {
      var proto = H && H.prototype;
      if (!proto || !proto.attachMedia || proto.attachMedia.__ax) return false;
      var o = proto.attachMedia;
      proto.attachMedia = function (m) { if (m) m.__axHls = this; return o.apply(this, arguments); };
      proto.attachMedia.__ax = true;
    });
    hookGlobal('shaka', function (ns) {
      var proto = ns && ns.Player && ns.Player.prototype;
      if (!proto || !proto.load || proto.load.__ax) return false;
      ['load', 'attach'].forEach(function (name) {
        var o = proto[name];
        if (!o) return;
        proto[name] = function () {
          var e = tryCall(function () { return this.getMediaElement(); }.bind(this), null);
          if (e) e.__axShaka = this;
          return o.apply(this, arguments);
        };
        proto[name].__ax = true;
      });
    });
    hookGlobal('dashjs', function (ns) {
      var f = ns && ns.MediaPlayer;
      if (typeof f !== 'function' || f.__ax) return false;
      var wrapped = function () {
        var factory = f.apply(this, arguments);
        var create = factory && factory.create;
        if (create) factory.create = function () {
          var p = create.apply(this, arguments);
          ['initialize', 'attachView'].forEach(function (name) {
            var o = p && p[name];
            if (o) p[name] = function (view) {
              if (view && view.tagName) view.__axDash = p;
              return o.apply(this, arguments);
            };
          });
          return p;
        };
        return factory;
      };
      Object.keys(f).forEach(function (k) { wrapped[k] = f[k]; });
      wrapped.__ax = true;
      ns.MediaPlayer = wrapped;
    });
  }

  function siteApi(el) {
    return tryCall(function () {
      var yt = closestDeep(el, '.html5-video-player');
      if (yt && typeof yt.getVolume === 'function' && typeof yt.setVolume === 'function') return ytApi(yt);
      var jw = typeof window.jwplayer === 'function' ? window.jwplayer() : null;
      if (jw && typeof jw.setVolume === 'function' && jw.getContainer && jw.getContainer().contains(el)) {
        return jwApi(jw);
      }
      var vjs = closestDeep(el, '.video-js');
      if (vjs && vjs.player && typeof vjs.player.volume === 'function') return vjsApi(vjs.player);
      return null;
    }, null);
  }

  // Whether the element takes part in the page's layout and is not hidden by the page: not
  // `display:none` itself or in an ancestor, not in a hidden subtree (`hidden` attribute,
  // `content-visibility`), in the document, and none of its inline styles (its own and its
  // ancestors') hides it (`display:none`, `visibility:hidden`, `opacity:0`: how a player that
  // skips its ad usually hides the ad's layer, often leaving the element playing, its sound
  // included). The stylesheet's `visibility` / `opacity` are not read: a takeover forces them
  // on the covered element, so only what the page wrote inline shows its intent.
  function hiddenInline(n) {
    var st = n.style;
    if (!st) return false;
    return st.display === 'none' || st.visibility === 'hidden' || st.visibility === 'collapse' ||
      st.opacity === '0' || n.hidden === true;
  }
  function displayed(el) {
    try {
      if (!el.isConnected) return false;
      for (var n = el; n && n.nodeType === 1; n = n.parentNode || null) {
        if (hiddenInline(n)) return false;
        if (n.parentNode && n.parentNode.nodeType === 11) n = n.parentNode.host;
      }
      if (typeof el.checkVisibility === 'function') return el.checkVisibility();
      return getComputedStyle(el).display !== 'none' && el.getClientRects().length > 0;
    } catch (e) { return true; }
  }

  function describe(el) {
    var r = el.getBoundingClientRect();
    var buffered = 0;
    try {
      for (var i = 0; i < el.buffered.length; i++) {
        if (el.buffered.start(i) <= el.currentTime + 0.5) buffered = Math.max(buffered, el.buffered.end(i));
      }
    } catch (e) {}
    var api = siteApi(el);
    var captions = [], caption = -1, cue = '';
    var own = ownCaptions(el);
    var siteCaptions = api && api.captions ? tryCall(api.captions, null) : null;
    if (siteCaptions) {
      siteCaptions.labels.forEach(function (label, i) { captions.push({ index: i, label: label }); });
      caption = siteCaptions.index;
    } else if (el.textTracks) {
      for (var j = 0; j < el.textTracks.length; j++) {
        var t = el.textTracks[j];
        if (t.kind !== 'subtitles' && t.kind !== 'captions') continue;
        captions.push({ index: j, label: t.label || t.language || ('Track ' + (captions.length + 1)) });
        watchTrack(t);
        // Axion's player draws the cues itself: the track Axion shows (or the page showed
        // natively) is kept `hidden`, which still loads and fires its cues but does not draw
        // them a second time.
        if (own && t.mode === 'showing') { t.__axCap = true; t.mode = 'hidden'; }
        if (t.__axCap || t.mode === 'showing') caption = j;
        if (own && t.__axCap && !cue) cue = cueText(t);
      }
    }
    if (own && !cue) cue = domCaption();
    if (!own) restoreTracks(el);
    // What was found for captions, logged when it changes (see `Probe` in the browser log).
    var qChoice0 = choose(el, api, 'qualities'), aChoice0 = choose(el, api, 'audio');
    var capKey = JSON.stringify([api ? (api.name || 'site') : 'none', captions.length, caption,
      el.textTracks ? el.textTracks.length : -1, qChoice0 ? qChoice0.api.name + qChoice0.list.labels.length : 0,
      aChoice0 ? aChoice0.api.name + aChoice0.list.labels.length : 0]);
    if (isTop && el.__axCapKey !== capKey) {
      el.__axCapKey = capKey;
      log(MARK + JSON.stringify({ t: 'probe', event: 'captions', frame: location.href, api: api ? (api.name || 'site') : 'none',
        quality: qChoice0 ? qChoice0.api.name + ':' + qChoice0.list.labels.join('|') : null,
        audio: aChoice0 ? aChoice0.api.name + ':' + aChoice0.list.labels.join('|') : null,
        site: !!siteCaptions, found: captions.map(function (c) { return c.label; }), shown: caption,
        textTracks: el.textTracks ? Array.prototype.map.call(el.textTracks, function (t) { return t.kind + ':' + t.mode + ':' + (t.label || t.language); }) : [] }));
    }
    var choices = function (list) { return list ? list.labels.map(function (label) { return { label: String(label) }; }) : []; };
    var qChoice = qChoice0, aChoice = aChoice0;
    var siteQuality = qChoice && qChoice.list;
    var siteAudio = (aChoice && aChoice.list) || audioTrackList(el.audioTracks);
    var siteVolume = api && api.volume ? tryCall(api.volume, null) : null;
    var siteRates = api && api.rates ? tryCall(api.rates, []) : [];
    return {
      id: el.__axId, kind: el.tagName === 'VIDEO' ? 'video' : 'audio',
      x: r.left, y: r.top, w: r.width, h: r.height, vw: el.videoWidth || 0, vh: el.videoHeight || 0,
      fit: el.tagName === 'VIDEO' ? (getComputedStyle(el).objectFit || '') : '',
      hidden: el.tagName === 'VIDEO' && !displayed(el),
      paused: el.paused, ended: el.ended, time: el.currentTime || 0,
      duration: isFinite(el.duration) ? el.duration : 0, live: isLive(el),
      preview: isPreview(el),
      loading: !el.ended && !el.error && el.readyState < 3 && (!el.paused || el.networkState === 2),
      ready: el.readyState,
      volume: siteVolume ? siteVolume[0] : el.volume, muted: siteVolume ? siteVolume[1] : el.muted,
      rate: el.playbackRate, buffered: buffered,
      captions: captions, caption: caption, cue: cue, native: !!el.__axNative,
      qualities: choices(siteQuality), quality: siteQuality ? siteQuality.index : 0,
      audio_tracks: choices(siteAudio), audio_track: siteAudio ? siteAudio.index : 0,
      rates: siteRates || [],
      trusted: TRUSTED,
      src: el.currentSrc || el.src || '', poster: el.poster || '', frame: location.href,
      fullscreen: !!document.fullscreenElement &&
        (document.fullscreenElement === el || document.fullscreenElement.contains(el)) || (takeover && takeover.el === el) || false
    };
  }

  function session() {
    var m = navigator.mediaSession && navigator.mediaSession.metadata;
    var prev = !!handlers.previoustrack, next = !!handlers.nexttrack;
    var pos = positionState ? { pos_duration: positionState.duration, pos_time: positionState.position,
      pos_rate: positionState.rate, pos_at: positionState.at / 1000 } : {};
    if (childSession) { prev = prev || childSession.prev; next = next || childSession.next; }
    if (!m) {
      if (!childSession && !prev && !next) return null;
      var c = childSession || { title: '', artist: '', album: '', artwork: '' };
      return Object.assign({ title: c.title, artist: c.artist, album: c.album, artwork: c.artwork, prev: prev, next: next }, pos);
    }
    var art = '';
    if (m.artwork && m.artwork.length) {
      try { art = new URL(m.artwork[m.artwork.length - 1].src, document.baseURI).href; } catch (e) {}
    }
    return Object.assign({ title: m.title || '', artist: m.artist || '', album: m.album || '', artwork: art, prev: prev, next: next }, pos);
  }

  // The page's own preview picture (Open Graph / Twitter card), for the Playlist's thumbnail.
  function pageImage() {
    var m = document.querySelector('meta[property="og:image"],meta[name="og:image"],meta[name="twitter:image"],meta[property="twitter:image"]');
    var url = m && m.getAttribute('content');
    if (!url) return '';
    try { return new URL(url, document.baseURI).href; } catch (e) { return ''; }
  }

  function schedule() { if (!timer) timer = setTimeout(report, 120); }
  function report() {
    timer = 0;
    try { followTakeover(); } catch (e) {}
    var list = [];
    media.forEach(function (el) {
      if (isCall(el)) return;
      // Nothing loaded (a page that cleared its element when the track or the page changed):
      // there is nothing to show or control.
      if (el.paused && !el.currentSrc && !el.src && !el.srcObject) return;
      if (el.isConnected) { el.__axGoneAt = 0; el.__axDetached = false; list.push(describe(el)); return; }
      if (!el.paused) { list.push(describe(el)); return; }
      var hasSource = !!(el.currentSrc || el.src || el.srcObject);
      if (el.__axDetached && hasSource) { list.push(describe(el)); return; }
      // Left the document while paused (a site swapping its element): kept for a while, so
      // the card stays on its play button until the page's new element takes over.
      var now = Date.now();
      if (!el.__axGoneAt) el.__axGoneAt = now;
      if (now - el.__axGoneAt < KEEP) { list.push(describe(el)); return; }
      // Really gone: forgotten (a later play() registers it again).
      media.delete(el);
    });
    children.forEach(function (players, win) {
      var f = frameOf(win);
      if (!f) {
        players.forEach(function (p) { childOf.delete(p.id); });
        children.delete(win);
        return;
      }
      var r = f.getBoundingClientRect();
      var ox = r.left + f.clientLeft, oy = r.top + f.clientTop;
      var inFullscreen = !!document.fullscreenElement && (document.fullscreenElement === f || document.fullscreenElement.contains(f));
      players.forEach(function (p) {
        var q = Object.assign({}, p);
        q.x += ox; q.y += oy;
        q.fullscreen = q.fullscreen || inFullscreen;
        list.push(q);
      });
    });
    var s = session();
    if (isTop) {
      var msg = JSON.stringify({ t: 'state', players: list, viewport: [window.innerWidth, window.innerHeight], dpr: window.devicePixelRatio, session: s, image: list.length ? pageImage() : '' });
      if (msg !== lastSent) { lastSent = msg; log(MARK + msg); }
    } else {
      var key = JSON.stringify([list, s]);
      if (key !== lastSent) { lastSent = key; parent.postMessage({ s: SECRET, k: 'state', players: list, session: s }, '*'); }
    }
  }

  function event(e) {
    if (isTop) log(MARK + JSON.stringify({ t: 'event', event: e }));
    else parent.postMessage({ s: SECRET, k: 'event', event: e }, '*');
  }

  function find(id) {
    var found = null;
    media.forEach(function (el) { if (el.__axId === id) found = el; });
    return found;
  }

  // Tells the site its viewport is the whole window now (or again), so it lays out for it.
  function relayout() {
    var fire = function () { try { window.dispatchEvent(new Event('resize')); } catch (e) {} };
    setTimeout(fire, 0);
    setTimeout(fire, 300);
  }

  // The video covers the whole window: by stylesheet rules (!important, so the site's own
  // inline `width`/`top`... from its resize logic cannot undo them), with the ancestors that
  // would trap `position:fixed` freed of transform/contain/filter, in every shadow root on the
  // way up. Everything is restored on exit.
  function setTakeover(el, on) {
    if (on && takeover && takeover.el === el) return;
    // Another element of the page is the video now (a player whose ad ran in its own element
    // hands over to the content's): the cover moves to it, else it would stay on the finished
    // ad while the content plays hidden underneath.
    if (on && takeover) setTakeover(null, false);
    if (on && !takeover) {
      takeover = { el: el, style: el.getAttribute('style'), overflow: document.documentElement.style.overflow,
        ancestors: [], styles: [] };
      var roots = new Set();
      var addRootStyle = function (root) {
        if (root === document || roots.has(root)) return;
        roots.add(root);
        var s = document.createElement('style');
        s.textContent = takeoverRules('');
        root.appendChild(s);
        takeover.styles.push(s);
      };
      el.setAttribute('data-axion-takeover', '');
      var node = el;
      while (node) {
        var root = node.getRootNode && node.getRootNode();
        if (root && root !== document && root.host) addRootStyle(root);
        var up = node.parentNode;
        if (!up || up.nodeType === 9) break;
        if (up.nodeType === 11) up = up.host;
        if (!up || up === document.documentElement) break;
        up.setAttribute('data-axion-anc', '');
        takeover.ancestors.push(up);
        node = up;
      }
      // Inline copy of the cover as a fallback (a page's CSP may refuse the stylesheet).
      el.style.cssText += ';' + COVER;
      document.documentElement.classList.add('axion-takeover');
      document.documentElement.style.overflow = 'hidden';
      // Hiding an ad's element fires no media event: look at the cover often while it is on.
      if (!followTimer) {
        followTimer = setInterval(function () { try { followTakeover(); } catch (e) {} }, 250);
        if (followTimer && followTimer.unref) followTimer.unref();
      }
      relayout();
    } else if (!on && takeover) {
      if (takeover.style === null) takeover.el.removeAttribute('style'); else takeover.el.setAttribute('style', takeover.style);
      takeover.el.removeAttribute('data-axion-takeover');
      takeover.ancestors.forEach(function (a) { a.removeAttribute('data-axion-anc'); });
      takeover.styles.forEach(function (s) { if (s.parentNode) s.parentNode.removeChild(s); });
      document.documentElement.classList.remove('axion-takeover');
      document.documentElement.style.overflow = takeover.overflow;
      takeover = null;
      if (followTimer) { clearInterval(followTimer); followTimer = 0; }
      relayout();
    }
  }

  // Keeps the cover on the video that plays. Players with a pre-roll often run the ad in an
  // element of its own over the content's and hide or remove it when the ad ends (or is
  // skipped): once another video of the fullscreen player plays while the covered one has
  // finished or left the document, the cover moves to it. A covered element that is gone with
  // nothing to move to gives the page back (the browser asks again for its next video).
  function followTakeover() {
    if (!takeover) return;
    var el = takeover.el;
    var gone = !el.isConnected;
    // An ad that was skipped is hidden (display:none, its container removed or hidden) while
    // its element keeps playing, so "plays" alone does not keep the cover on it: it must also
    // show a picture. Else the window stays black around a hidden ad whose sound goes on.
    var hidden = !gone && !displayed(el);
    // A covered element that plays but whose clock stands still (an ad's black tail, a stream
    // that was cut) is no picture either, once another video plays.
    var now = Date.now(), stuck = false;
    if (!gone && !el.paused && !el.ended) {
      var c = takeover.clock;
      if (!c || c.time !== el.currentTime) takeover.clock = { time: el.currentTime, at: now };
      else stuck = now - c.at > STALL_MS;
    } else takeover.clock = null;
    if (!gone && !hidden && !stuck && !el.paused && !el.ended) return;
    var fs = document.fullscreenElement;
    var next = null, nextPicture = null;
    media.forEach(function (m) {
      if (m === el || m.tagName !== 'VIDEO' || !m.isConnected || m.paused || m.ended || isCall(m)) return;
      if (!displayed(m)) return;
      if (!(fs ? (fs === m || fs.contains(m)) : !isPreview(m))) return;
      if (!next) next = m;
      if (!nextPicture && m.videoWidth > 0) nextPicture = m;
    });
    next = nextPicture || next;
    if (next) setTakeover(next, true);
    else if (gone || hidden) setTakeover(null, false);
  }

  function apply(el, c) {
    var v = c.value;
    // The user's volume controls: this is their video now, not a hover preview.
    if (!c.quiet && (c.action === 'volume' || c.action === 'mute')) el.__axTouched = true;
    var api = siteApi(el);
    switch (c.action) {
      case 'play': holdUntil = 0; ownPlay = true; try { el.play(); } finally { ownPlay = false; } break;
      case 'pause': el.pause(); break;
      case 'stop':
        // Stop: paused, back at the start. A live stream has no start: it just pauses.
        el.pause();
        if (!isLive(el) && isFinite(el.duration)) { try { el.currentTime = 0; } catch (e) {} }
        break;
      case 'toggle':
        if (el.paused || el.ended) { holdUntil = 0; ownPlay = true; try { el.play(); } finally { ownPlay = false; } }
        else pauseAll(1);
        break;
      case 'seek':
        // The element holds a chunk of the track (the page's position state says the track is
        // longer): the page's own seek handler knows where to go.
        if (positionState && !(el.duration >= 0.5 * positionState.duration) && handlers.seekto) {
          try { handlers.seekto({ action: 'seekto', seekTime: Math.max(0, v) }); break; } catch (e) {}
        }
        el.currentTime = Math.max(0, v); break;
      case 'skip': el.currentTime = Math.max(0, el.currentTime + v); break;
      case 'volume':
        v = Math.min(1, Math.max(0, v));
        el.volume = v;
        if (v > 0) el.muted = false;
        // The site's own player keeps its volume (and would put its own back on the element).
        if (api && api.setVolume) tryCall(function () { api.setVolume(v); if (v > 0 && api.setMuted) api.setMuted(false); });
        break;
      case 'mute':
        el.muted = !!v;
        if (api && api.setMuted) tryCall(function () { api.setMuted(!!v); });
        break;
      case 'rate':
        el.playbackRate = v;
        if (api && api.setRate) tryCall(function () { api.setRate(v); });
        break;
      case 'caption':
        if (api && api.captions && tryCall(api.captions, null)) { tryCall(function () { api.setCaption(v); }); break; }
        // `hidden`: the cues load and fire, Axion's player draws them (see `describe`).
        for (var i = 0; i < el.textTracks.length; i++) {
          var tr = el.textTracks[i];
          watchTrack(tr);
          tr.__axCap = (i === v);
          tr.mode = (i === v) ? 'hidden' : 'disabled';
        }
        break;
      case 'quality': {
        var qc = choose(el, api, 'qualities');
        if (qc && qc.api.setQuality) tryCall(function () { qc.api.setQuality(v); });
        break;
      }
      case 'audiotrack':
        var ac = choose(el, api, 'audio');
        if (ac && ac.api.setAudio) { tryCall(function () { ac.api.setAudio(v); }); break; }
        if (el.audioTracks) {
          for (var k = 0; k < el.audioTracks.length; k++) el.audioTracks[k].enabled = (k === v);
        }
        break;
      case 'takeover': setTakeover(el, !!v); break;
      case 'pipstate': if (PAGE_PIP) pipState(el, !!v); break;
      case 'probe':
        log(MARK + JSON.stringify({ t: 'probe', frame: location.href, src: el.currentSrc, ready: el.readyState,
          network: el.networkState, error: el.error && el.error.code, paused: el.paused,
          jw: window.jwplayer && window.jwplayer().getState && window.jwplayer().getState(),
          jwError: (document.querySelector('.jw-error-msg, .jw-error-text') || {}).textContent,
          h264: window.MediaSource && MediaSource.isTypeSupported('video/mp4; codecs="avc1.42E01E"'),
          aac: window.MediaSource && MediaSource.isTypeSupported('audio/mp4; codecs="mp4a.40.2"'),
          mp4: el.canPlayType('video/mp4; codecs="avc1.42E01E, mp4a.40.2"') }));
        break;
      case 'fullscreen':
        if (v) { if (el.requestFullscreen) el.requestFullscreen().catch(function () { setTakeover(el, true); }); else setTakeover(el, true); }
        else { setTakeover(el, false); if (document.fullscreenElement) document.exitFullscreen(); }
        break;
    }
    schedule();
  }

  // Pauses what plays in this frame and, by message, in the child frames; then looks again
  // after a moment: sites start their element again, or swap it for a new one, and a pause
  // that did not stick is repeated, then asked of the page's own `pause` handler.
  function pauseAll(depth) {
    var n = 0;
    holdUntil = Date.now() + HOLD_MS;
    media.forEach(function (el) { if (!el.paused) { n++; try { el.pause(); } catch (e) {} } });
    children.forEach(function (players, win) {
      try { win.postMessage({ s: SECRET, k: 'cmd', cmd: { id: '*', action: 'pauseall' } }, '*'); } catch (e) {}
    });
    if (depth > 1) return n;
    setTimeout(function () {
      scan();
      var still = 0;
      media.forEach(function (el) { if (!el.paused && !isCall(el)) { still++; try { el.pause(); } catch (e) {} } });
      if (still && handlers.pause) { try { handlers.pause({ action: 'pause' }); } catch (e) {} }
      if (isTop) log(MARK + JSON.stringify({ t: 'probe', event: 'pauseall', frame: location.href, paused: n, still: still,
        handler: !!handlers.pause }));
      schedule();
    }, 200);
    return n;
  }

  // The page's volume: every media element of this frame and, by message, of the child frames
  // (the tab's volume slider). Previews are not marked as touched by it.
  function setAllVolume(c) {
    var one = { id: '', action: 'volume', value: c.value, quiet: true };
    media.forEach(function (el) { if (!isCall(el)) apply(el, one); });
    children.forEach(function (players, win) {
      try { win.postMessage({ s: SECRET, k: 'cmd', cmd: c }, '*'); } catch (e) {}
    });
  }

  function cmd(c) {
    if (c.action === 'pauseall') { pauseAll(1); schedule(); return; }
    if (c.id === '*' && c.action === 'volume') { setAllVolume(c); return; }
    if (c.id === '*' && c.action === 'record') { setRecording(c.value); return; }
    if (c.action === 'prev' || c.action === 'next') {
      var name = c.action === 'prev' ? 'previoustrack' : 'nexttrack';
      var h = handlers[name];
      if (h) { try { h({ action: name }); } catch (e) {} schedule(); return; }
      var w = childOf.get(c.id);
      if (w) w.postMessage({ s: SECRET, k: 'cmd', cmd: c }, '*');
      return;
    }
    var el = find(c.id);
    if (el) {
      apply(el, c);
      if (isTop) {
        setTimeout(function () {
          log(MARK + JSON.stringify({ t: 'probe', event: 'cmd-result', action: c.action, id: c.id, found: true,
            paused: el.paused, connected: el.isConnected, time: el.currentTime }));
        }, 250);
      }
      return;
    }
    var win = childOf.get(c.id);
    if (!win) {
      if (isTop) log(MARK + JSON.stringify({ t: 'probe', event: 'cmd-result', action: c.action, id: c.id, found: false }));
      return;
    }
    // A player in a child frame: fullscreen goes to its iframe here (only this frame has
    // the user activation), the child fills the iframe with the video.
    if (c.action === 'fullscreen') {
      var f = frameOf(win);
      if (c.value && f && f.requestFullscreen) {
        f.requestFullscreen().catch(function () {});
        win.postMessage({ s: SECRET, k: 'cmd', cmd: { id: c.id, action: 'takeover', value: true } }, '*');
        return;
      }
      if (!c.value) {
        if (document.fullscreenElement) document.exitFullscreen();
        win.postMessage({ s: SECRET, k: 'cmd', cmd: { id: c.id, action: 'takeover', value: false } }, '*');
        return;
      }
    }
    win.postMessage({ s: SECRET, k: 'cmd', cmd: c }, '*');
  }

  window.addEventListener('message', function (e) {
    var d = e.data;
    if (!d || d.s !== SECRET) return;
    if (d.k === 'cmd' && e.source === parent && !isTop) { cmd(d.cmd); return; }
    if (!frameOf(e.source)) return;
    if (d.k === 'state') {
      var before = children.get(e.source) || [];
      var now = {};
      d.players.forEach(function (p) { now[p.id] = true; childOf.set(p.id, e.source); });
      before.forEach(function (p) { if (!now[p.id]) childOf.delete(p.id); });
      children.set(e.source, d.players);
      if (d.session) childSession = d.session;
      schedule();
    } else if (d.k === 'event') {
      event(d.event);
    }
  });

  // The page's own Picture-in-Picture (`video.requestPictureInPicture()`, the PiP button of
  // YouTube, Twitch, TikTok...). Chromium has no window for it here and refuses ("not
  // available"), so the request goes to Axion's PiP window instead, and the page is told what
  // the API tells it (`pictureInPictureElement`, the enter/leave events, a window object).
  var PAGE_PIP = __AXION_PAGE_PIP__;
  // Without Axion's window for it, a page must not find Document Picture-in-Picture at all: a
  // request that opened as a tab (or nowhere) leaves it showing its "floating player" placeholder.
  if (!__AXION_DOC_PIP__) {
    try { delete window.documentPictureInPicture; } catch (e) {}
    try { if ('documentPictureInPicture' in window) Object.defineProperty(window, 'documentPictureInPicture', { value: undefined, configurable: true }); } catch (e) {}
  }
  var pipVideo = null, pipWindow = null, pipPending = [];
  function pipFire(el, type, w) {
    var ev;
    try { ev = new PictureInPictureEvent(type, { bubbles: true, pictureInPictureWindow: w }); }
    catch (e) { ev = new Event(type, { bubbles: true }); }
    try { el.dispatchEvent(ev); } catch (e) {}
  }
  function pipState(el, on) {
    if (on === (pipVideo === el)) return;
    if (on) {
      if (pipVideo) pipState(pipVideo, false);
      var w = new EventTarget();
      var size = function () { return { w: el.videoWidth || el.clientWidth || 0, h: el.videoHeight || el.clientHeight || 0 }; };
      Object.defineProperty(w, 'width', { get: function () { return size().w; } });
      Object.defineProperty(w, 'height', { get: function () { return size().h; } });
      pipVideo = el; pipWindow = w;
      pipFire(el, 'enterpictureinpicture', w);
      var waiting = pipPending; pipPending = [];
      waiting.forEach(function (p) { if (p.el === el) { clearTimeout(p.timer); p.resolve(w); } else pipPending.push(p); });
    } else {
      pipVideo = null; pipWindow = null;
      pipFire(el, 'leavepictureinpicture');
    }
  }
  if (PAGE_PIP && window.HTMLVideoElement && location.protocol !== 'axion:') {
    HTMLVideoElement.prototype.requestPictureInPicture = function () {
      var el = this;
      var fail = function (name, msg) { return Promise.reject(new DOMException(msg, name)); };
      if (el.disablePictureInPicture) return fail('InvalidStateError', 'Picture-in-Picture is disabled for this video.');
      if (el.readyState === 0) return fail('InvalidStateError', 'The video has no metadata yet.');
      if (pipVideo === el && pipWindow) return Promise.resolve(pipWindow);
      if (navigator.userActivation && !navigator.userActivation.isActive) {
        return fail('NotAllowedError', 'Picture-in-Picture needs a user gesture.');
      }
      register(el);
      // The browser must know the player before it hears of the request.
      if (timer) clearTimeout(timer);
      report();
      return new Promise(function (resolve, reject) {
        var p = { el: el, resolve: resolve };
        // Axion answers at once; a request it does not carry out (not a real player) times out.
        p.timer = setTimeout(function () {
          pipPending = pipPending.filter(function (q) { return q !== p; });
          reject(new DOMException('Picture-in-Picture could not be started.', 'NotAllowedError'));
        }, 2500);
        pipPending.push(p);
        event({ e: 'pip', id: el.__axId, on: true });
      });
    };
    try {
      Object.defineProperty(Document.prototype, 'pictureInPictureElement', {
        configurable: true, enumerable: true,
        get: function () { return pipVideo && pipVideo.isConnected && pipVideo.ownerDocument === this ? pipVideo : null; }
      });
      Document.prototype.exitPictureInPicture = function () {
        var el = pipVideo;
        if (!el) return Promise.reject(new DOMException('No Picture-in-Picture element.', 'InvalidStateError'));
        event({ e: 'pip', id: el.__axId, on: false });
        pipState(el, false);
        return Promise.resolve();
      };
    } catch (e) {}
  }

  // Single-page sites change the page without loading one: what the old page had removed
  // (and left paused) is gone for good then, with no grace period.
  function navigated() {
    media.forEach(function (el) { if (!el.isConnected && !el.__axDetached) media.delete(el); });
    schedule();
  }
  ['pushState', 'replaceState'].forEach(function (name) {
    var original = history[name];
    history[name] = function () {
      var result = original.apply(this, arguments);
      setTimeout(navigated, 0);
      return result;
    };
  });
  window.addEventListener('popstate', navigated);
  window.addEventListener('hashchange', navigated);
  window.addEventListener('yt-navigate-finish', navigated);

  document.addEventListener('fullscreenchange', function () {
    if (!document.fullscreenElement) setTakeover(null, false);
    schedule();
  });
  window.addEventListener('scroll', schedule, { passive: true, capture: true });
  window.addEventListener('resize', schedule);
  window.addEventListener('pagehide', function () {
    media.clear(); children.clear(); childOf.clear();
    if (timer) clearTimeout(timer);
    report();
  });
  document.addEventListener('DOMContentLoaded', scan);
  // New or changed media, <track> and <source> elements are looked at soon after the DOM changes
  // (at most every 400 ms); the timer below catches what no mutation shows (a library's own state).
  var domTimer = 0;
  var relevant = function (n) {
    return n.nodeType === 1 && (/^(VIDEO|AUDIO|TRACK|SOURCE)$/.test(n.tagName) || !!(n.querySelector && n.querySelector('video,audio')));
  };
  tryCall(function () {
    new MutationObserver(function (records) {
      if (domTimer) return;
      var hit = records.some(function (r) {
        return Array.prototype.some.call(r.addedNodes, relevant) || Array.prototype.some.call(r.removedNodes, relevant) ||
          (r.type === 'attributes' && /^(SOURCE|TRACK)$/.test(r.target.tagName));
      });
      if (!hit) return;
      domTimer = setTimeout(function () { domTimer = 0; scan(); schedule(); }, 400);
    }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ['src', 'label', 'srclang', 'kind', 'size', 'res', 'data-res'] });
  });
  patchLibs();
  setInterval(function () { patchLibs(); findGlobals(); scan(); schedule(); }, 2000);
  findGlobals();
  scan();

  Object.defineProperty(window, '__axionMedia', { value: Object.freeze({ cmd: cmd }) });
})();

#!/usr/bin/env python3
"""Test server for the tab selection check (see run.sh).

Pages (every button sits at a fixed place, so the click probe can press it):
  /          the opener: a link to a form in a new tab (20,20), a sign-in popup with
             `window.open` (20,100), a form posting into a new tab (20,180), a link to a form
             in the same tab (20,260)
  /form?n=N  a sign-in form (filled in by its script), its button at (20,140)
  /submit    POST: 303 to /done
  /done?n=N  tells its opener (if any) and closes itself after 1.5 s, like sign-in popups do
  /log?msg=M a page's report
  /chain?n=N a chain of pages for the back/forward check (history.sh): a link to page N+1
             (20,20), a link to /other in a new tab (20,100, fixed), a text field; page 3 is
             tall, and its first load scrolls down and fills the field (what a user did), later
             loads report where they stand
  /other     another page

Every request and report is one line on stdout: `<seconds> <what>`.
"""

import http.server
import sys
import time
import urllib.parse

START = time.monotonic()


def log(*parts):
    print(f"{time.monotonic() - START:7.2f}", *parts, flush=True)


BUTTON = "display:block;position:absolute;left:{x}px;top:{y}px;width:300px;height:60px;font-size:20px"

INDEX = """<!doctype html><title>Index</title><body style="margin:0">
<a href="/form?n=blank" target="_blank" style="{b1}">form in a new tab</a>
<button style="{b2}" onclick="window.open('/form?n=popup','signin','width=500,height=600')">sign-in popup</button>
<form method=post action="/submit?n=postblank" target="_blank"><input type=hidden name=q value=x>
<button style="{b3}">POST into a new tab</button></form>
<a href="/form?n=same" style="{b4}">form in this tab</a>
<script>
window.addEventListener('message', e => {{
  document.title = 'got ' + e.data;
  fetch('/log?msg=' + encodeURIComponent('opener got ' + e.data));
}});
document.addEventListener('visibilitychange', () => fetch('/log?msg=index-' + document.visibilityState));
fetch('/log?msg=index-loaded');
</script>""".format(
    b1=BUTTON.format(x=20, y=20),
    b2=BUTTON.format(x=20, y=100),
    b3=BUTTON.format(x=20, y=180),
    b4=BUTTON.format(x=20, y=260),
)

FORM = """<!doctype html><title>Form {n}</title><body style="margin:0">
<form method=post action="/submit?n={n}">
<input id=u name=username autocomplete=username style="position:absolute;left:20px;top:20px;width:300px;height:40px">
<input id=p name=password type=password autocomplete=current-password
  style="position:absolute;left:20px;top:80px;width:300px;height:40px">
<button style="position:absolute;left:20px;top:140px;width:300px;height:60px">Sign in</button>
</form><script>
document.addEventListener('visibilitychange', () => fetch('/log?msg=form-{n}-' + document.visibilityState));
fetch('/log?msg=form-loaded-{n}-' + document.visibilityState);
document.getElementById('u').value = 'user';
document.getElementById('p').value = 'secret-pass-1';
</script>"""

DONE = """<!doctype html><title>Done {n}</title><body>done {n}<script>
document.addEventListener('visibilitychange', () => fetch('/log?msg=done-{n}-' + document.visibilityState));
fetch('/log?msg=done-loaded-{n}-' + document.visibilityState);
if (window.opener) {{
  window.opener.postMessage('signed-in', '*');
  setTimeout(() => window.close(), 1500);
}}
</script>"""


CHAIN = """<!doctype html><title>Chain {n}</title><body style="margin:0;height:{height}px">
<a href="/chain?n={next}" style="{b1}">next page</a>
<a href="/other" target="_blank" style="{b2};position:fixed">other page in a new tab</a>
<input id=f style="position:fixed;left:20px;top:180px;width:300px;height:40px">
<script>
fetch('/log?msg=chain-loaded-{n}');
const first = !localStorage.getItem('chain-{n}');
localStorage.setItem('chain-{n}', '1');
if ({n} === 3 && first) {{
  // What the user did the first time: scrolled down and typed into the field.
  window.scrollTo(0, 1500);
  document.getElementById('f').value = 'typed-by-user';
}}
if ({n} === 3) setTimeout(() => {{
  fetch('/log?msg=chain-3-scroll-' + Math.round(window.scrollY));
  fetch('/log?msg=chain-3-field-' + encodeURIComponent(document.getElementById('f').value || 'empty'));
}}, 2000);
</script>"""

OTHER = """<!doctype html><title>Other</title><body>another tab<script>
fetch('/log?msg=other-loaded');
</script>"""


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, body, code=200, headers=()):
        data = body.encode()
        self.send_response(code)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(data)))
        for name, value in headers:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        url = urllib.parse.urlparse(self.path)
        query = dict(urllib.parse.parse_qsl(url.query))
        n = query.get("n", "")
        if url.path == "/log":
            log("PAGE", query.get("msg"))
            return self.send("")
        if url.path == "/favicon.ico":
            return self.send("", 404)
        log("GET", self.path)
        if url.path == "/":
            return self.send(INDEX)
        if url.path == "/form":
            return self.send(FORM.format(n=n))
        if url.path == "/done":
            return self.send(DONE.format(n=n))
        if url.path == "/chain":
            k = int(n or "1")
            height = 6000 if k == 3 else 800
            b1, b2 = BUTTON.format(x=20, y=20), BUTTON.format(x=20, y=100)
            return self.send(CHAIN.format(n=k, next=k + 1, height=height, b1=b1, b2=b2))
        if url.path == "/other":
            return self.send(OTHER)
        return self.send("not found", 404)

    def do_POST(self):
        length = int(self.headers.get("Content-Length") or 0)
        self.rfile.read(length)
        log("POST", self.path)
        url = urllib.parse.urlparse(self.path)
        query = dict(urllib.parse.parse_qsl(url.query))
        if url.path == "/submit":
            location = "/done?n=" + query.get("n", "")
            return self.send("", 303, [("Location", location), ("Set-Cookie", "sid=1; Path=/")])
        return self.send("not found", 404)


http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()

#!/usr/bin/env python3
"""Test server for the two-window session check (see run.sh).

Pages:
  /a       window A: logs in as alice (cookie + localStorage), reports every second, logs in as
           carol after 45 s
  /b       window B: reports, logs out after 8 s, logs in as bob after 16 s
  /login?user=NAME   sets `sid=NAME` (HttpOnly, like a real session)
  /logout            removes `sid`
  /report?w=W&ls=V   logs what window W sees: the cookie it sent and its localStorage

Every report is one line on stdout: `<seconds> <window> sid=<value or -> ls=<value>`.
"""

import http.server
import sys
import time
import urllib.parse

START = time.monotonic()

PAGE = """<!doctype html><title>{w}</title><body>{w}<script>
const w = "{w}";
async function report() {{
  const ls = localStorage.getItem("k") || "-";
  await fetch("/report?w=" + w + "&ls=" + encodeURIComponent(ls));
}}
async function main() {{
  {start}
  setInterval(report, 1000);
  report();
}}
main();
</script>"""

A_START = """
  await fetch("/login?user=alice");
  localStorage.setItem("k", "alice");
  setTimeout(async () => { await fetch("/login?user=carol"); localStorage.setItem("k", "carol"); }, 45000);
"""

B_START = """
  setTimeout(async () => { await fetch("/logout"); localStorage.setItem("k", "none"); }, 8000);
  setTimeout(async () => { await fetch("/login?user=bob"); localStorage.setItem("k", "bob"); }, 16000);
"""


def sid(header):
    for part in (header or "").split(";"):
        name, _, value = part.strip().partition("=")
        if name == "sid":
            return value
    return "-"


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, body, headers=()):
        data = body.encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        for name, value in headers:
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        url = urllib.parse.urlparse(self.path)
        query = dict(urllib.parse.parse_qsl(url.query))
        if url.path == "/a":
            self.send(PAGE.format(w="A", start=A_START))
        elif url.path == "/b":
            self.send(PAGE.format(w="B", start=B_START))
        elif url.path == "/login":
            user = query.get("user", "x")
            self.send("ok", [("Set-Cookie", f"sid={user}; Path=/; Max-Age=3600; HttpOnly; SameSite=Lax")])
        elif url.path == "/logout":
            self.send("ok", [("Set-Cookie", "sid=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax")])
        elif url.path == "/report":
            t = time.monotonic() - START
            print(f"{t:6.1f} {query.get('w', '?')} sid={sid(self.headers.get('Cookie'))} ls={query.get('ls', '?')}",
                  flush=True)
            self.send("ok")
        else:
            self.send_error(404)


if __name__ == "__main__":
    port = int(sys.argv[1])
    http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()

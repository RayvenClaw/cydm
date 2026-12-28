#!/usr/bin/env python3
# Copyright (C) 2026 RayvenClaw
# SPDX-License-Identifier: GPL-3.0-only
"""Checks a running CYD-M over HTTP: python3 test/smoke.py <ip> <web password>

Installs plugins named smoke-*, removes them again and restores the plugin that was on screen.
"""
import base64
import gzip
import http.server
import json
import socket
import sys
import threading
import time
import urllib.error
import urllib.request

HOST, PASSWORD = sys.argv[1:3]
LOGIN = "Basic " + base64.b64encode(f"admin:{PASSWORD}".encode()).decode()


def call(method, path, body=None, auth=LOGIN, marker=True):
    headers = {"Authorization": auth} if auth else {}
    if marker:
        headers["X-CYDM"] = "1"
    if method == "POST" and body is None:
        body = b""
    if isinstance(body, str):
        body = body.encode()
    req = urllib.request.Request(f"http://{HOST}{path}", data=body, method=method, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=20) as r:
            return r.status, r.read()
    except urllib.error.HTTPError as e:
        return e.code, e.read()


def state():
    return json.loads(call("GET", "/api/state")[1])


def plugin(id):
    return next(p for p in state()["plugins"] if p["id"] == id)


def install(id, start, extra=""):
    src = f'return {{ name = "{id}", {extra} start = function(cfg) {start} end }}'
    return call("POST", f"/api/plugin?id={id}", src)


def log_after(mark):
    return "\n".join(json.loads(call("GET", f"/api/log?since={mark}")[1])["lines"])


def mark():
    return json.loads(call("GET", "/api/log?since=0")[1])["next"]


def test_access():
    assert call("GET", "/api/state", auth=None)[0] == 401
    assert call("GET", "/api/state", auth="Basic " + base64.b64encode(b"admin:wrong").decode())[0] == 401
    assert call("POST", "/api/run?id=", marker=False)[0] == 403
    assert b"<title>CYD-M</title>" in gzip.decompress(call("GET", "/")[1])


def test_rejects_bad_uploads():
    for id in ("../c/ping", "UPPER", "", "a" * 25):
        assert install(id, "")[0] == 400, id
    assert call("POST", "/api/plugin?id=smoke-bad", "return {")[0] == 400
    assert call("POST", "/api/plugin?id=smoke-bad", "return {}")[0] == 400
    assert call("POST", "/api/plugin?id=smoke-bad", "while true do end")[0] == 400
    assert call("POST", "/api/plugin?id=smoke-bad", b"\x1bLua")[0] == 400
    assert call("POST", "/api/plugin?id=smoke-bad", "x" * 33000)[0] == 413
    assert call("POST", "/api/update", b"not firmware" * 100)[0] == 400
    assert not any(p["id"] == "smoke-bad" for p in state()["plugins"])


def test_settings_and_secrets():
    extra = 'settings = {{ key = "tok", type = "secret" }, { key = "n", type = "number", default = 3 }},'
    m = mark()
    assert install("smoke-set", 'log("got", cfg.tok, cfg.n)', extra)[0] == 200
    assert call("POST", "/api/settings?id=smoke-set", '{"tok":"hush","n":7}')[0] == 200
    assert call("POST", "/api/settings?id=smoke-set", '{"n":"seven"}')[0] == 400
    p = plugin("smoke-set")
    assert p["values"] == {"tok": "", "n": 7} and p["secrets"] == ["tok"], p
    call("POST", "/api/run?id=smoke-set")
    assert "got hush 7" in log_after(m)


def test_runaway_and_errors_are_contained():
    cases = {
        "smoke-loop": ("while true do end", "ran for more than"),
        "smoke-mem": ("local t = {} while true do t[#t+1] = {} end", "not enough memory"),
        "smoke-err": ("timer.after(50, function() error('late') end)", "late"),
        "smoke-io": ("io.open('/c/x.json')", "io"),
    }
    lowest = state()["min_heap"]
    for id, (code, expect) in cases.items():
        assert install(id, code)[0] == 200
        call("POST", f"/api/run?id={id}")
        time.sleep(4 if id == "smoke-loop" else 0.6)
        assert expect in plugin(id)["error"], (id, plugin(id)["error"])
    assert state()["min_heap"] >= min(lowest, 10000), "a plugin took the memory the display needs"


def test_widgets_and_tap():
    m = mark()
    code = """
      local g = ui.grid { cols = 2 }
      ui.tile { parent = g, title = "Küche", value = "21,5 °C", on_click = function() log("tapped") end }
      ui.tile { parent = g, title = "µg/m³", value = 12, active = true }
      ui.slider { x = 20, y = 100, w = 200, value = 30 } ui.bar { x = 20, y = 130, w = 200, h = 10, value = 60 }
      ui.switch { x = 240, y = 90, value = true } ui.gauge { x = 200, y = 120, w = 80, h = 80, value = 42 }
      ui.button { x = 20, y = 150, text = "Go" }
      local s = json.encode { a = { 1, 2.5, "q\\"" }, b = true }
      local d = json.decode(s)
      log("json", d.a[1], d.a[2], d.a[3], d.b)
      timer.after(20, function() log("timer") end)"""
    status, text = install("smoke-ui", code)
    assert status == 200, text
    call("POST", "/api/run?id=smoke-ui")
    time.sleep(0.5)
    call("POST", "/api/tap?x=60&y=60")
    time.sleep(0.6)
    out = log_after(m)
    for want in ("tapped", "timer", 'json 1 2.5 q" true'):
        assert want in out, out
    bmp = call("GET", "/api/screen.bmp")[1]
    assert bmp[:2] == b"BM" and len(bmp) == 66 + 320 * 240 * 2
    assert len(set(bmp[66:][i:i + 2] for i in range(0, 153600, 2))) > 10, "screen looks blank"


def test_http():
    """The display has to reach this computer, so a firewall here fails it."""
    connections = set()

    class Server(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def do_GET(self):
            connections.add(self.client_address)
            self.send_response(200)
            if self.path == "/endless":  # like a camera; the display has to hang up
                self.send_header("Transfer-Encoding", "chunked")
                self.end_headers()
                try:
                    while True:
                        self.wfile.write(b"400\r\n" + b"x" * 1024 + b"\r\n")
                except OSError:
                    self.close_connection = True
                    return
            self.send_header("Content-Length", "2")
            self.end_headers()
            self.wfile.write(b"ok")
            self.close_connection = self.path == "/last"  # without saying so

        def log_message(self, *args):
            pass

    with socket.create_connection((HOST, 80)) as c:
        me = c.getsockname()[0]
    server = http.server.ThreadingHTTPServer((me, 0), Server)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    m = mark()
    code = f"""
      local paths, i = {{ "a", "b", "last", "c", "endless", "d" }}, 0
      local function go()
        i = i + 1
        if paths[i] then http.get("http://{me}:{server.server_port}/" .. paths[i], {{}}, function(status, body)
          log("got", paths[i], status, body) go() end) end
      end
      go()"""
    assert install("smoke-http", code)[0] == 200
    call("POST", "/api/run?id=smoke-http")
    time.sleep(4)
    server.shutdown()
    out = log_after(m)
    for want in ("got a 200 ok", "got b 200 ok", "got last 200 ok", "got c 200 ok", "got endless 0 Response is larger than 24 KB", "got d 200 ok"):
        assert want in out, (want, out)
    assert len(connections) == 3, "one connection until either side closed it, then another"


def test_https():
    """Needs the internet. letsencrypt.org has no RSA certificate, api.github.com has both kinds."""
    class Redirect(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(302)
            self.send_header("Location", "https://letsencrypt.org/robots.txt")
            self.send_header("Content-Length", "5")
            self.end_headers()
            self.wfile.write(b"moved")

        def log_message(self, *args):
            pass

    with socket.create_connection((HOST, 80)) as c:
        me = c.getsockname()[0]
    server = http.server.ThreadingHTTPServer((me, 0), Redirect)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    m = mark()
    code = f"""
      local urls = {{ "https://api.github.com/zen", "https://letsencrypt.org/robots.txt", "http://{me}:{server.server_port}/" }}
      local function go(i)
        if urls[i] then http.get(urls[i], {{}}, function(status, body)
          log("https", i, status, status == 0 and body or "") go(i + 1) end)
        else log("https end") end
      end go(1)"""
    assert install("smoke-https", code)[0] == 200
    call("POST", "/api/run?id=smoke-https")
    for _ in range(80):
        time.sleep(0.5)
        if "https end" in log_after(m):
            break
    server.shutdown()
    out = log_after(m)
    assert all(f"https {i} 200" in out for i in (1, 2, 3)), out


def test_no_leak_across_restarts():
    for _ in range(50):  # fills the log, which keeps 50 lines, so that it does not grow below
        call("POST", "/api/run?id=smoke-ui")
    before = state()["heap"]
    for _ in range(10):
        call("POST", "/api/run?id=smoke-ui")
    lost = before - state()["heap"]
    assert lost < 3000, f"{lost} bytes lost over 10 restarts"


if __name__ == "__main__":
    first = state()
    try:
        for name, fn in list(globals().items()):
            if name.startswith("test_"):
                fn()
                print("ok  ", name)
    finally:
        for p in state()["plugins"]:
            if p["id"].startswith("smoke-"):
                call("DELETE", f"/api/plugin?id={p['id']}")
        call("POST", f"/api/run?id={first['active']}")
    last = state()
    assert last["uptime"] >= first["uptime"], "the device restarted during the test"
    print(f"all passed, {last['heap'] // 1024} KB free, lowest {last['min_heap'] // 1024} KB")

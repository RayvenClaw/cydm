#!/usr/bin/env python3
# Copyright (C) 2026 RayvenClaw
# SPDX-License-Identifier: GPL-3.0-only
"""Measures what a hub costs: python3 bench.py target/release/cydm-hub [another one to compare]

Starts each program with simulated displays, first with no page open, then with the Displays page and with the page of one
display. Counts what goes to the displays and to the browser, and the processor time. Linux only, needs nothing but Python.
"""
import base64, hashlib, json, os, shutil, socket, struct, subprocess, sys, tempfile, threading, time, urllib.request, zlib

DISPLAYS, SECONDS, PASSWORD = 10, int(os.environ.get("SECONDS_EACH", 60)), "benchmark"
PLUGINS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../plugins")
count = {}


def add(key, n=1):
    count[key] = count.get(key, 0) + n


class Socket:
    """As much of a WebSocket as this needs."""

    def __init__(self, port, path, headers):
        self.s = socket.create_connection(("127.0.0.1", port))
        lines = "".join(f"{k}: {v}\r\n" for k, v in headers.items())
        self.s.sendall(f"GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                       f"Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: MDEyMzQ1Njc4OWFiY2RlZg==\r\n{lines}\r\n".encode())
        self.f = self.s.makefile("rb")
        assert b" 101 " in self.f.readline()
        while self.f.readline() != b"\r\n":
            pass

    def send(self, data, kind=2):
        size = len(data)
        head = bytes([0x80 | kind]) + (bytes([0x80 | size]) if size < 126 else b"\xfe" + struct.pack(">H", size) if size < 65536
                                       else b"\xff" + struct.pack(">Q", size))
        self.s.sendall(head + b"\0\0\0\0" + data)

    def receive(self):
        kind, size = self.f.read(2)
        if size > 125:
            size = struct.unpack(">H" if size == 126 else ">Q", self.f.read(2 if size == 126 else 8))[0]
        return kind & 15, self.f.read(size)


def picture(n):
    """320x240 like the firmware sends it: tiles with something like text, one of which changes."""
    px = bytearray(b"\x41\x08" * 320 * 240)
    for t in range(6):
        x0, y0 = 8 + t % 2 * 156, 30 + t // 2 * 70
        for y in range(y0, y0 + 62):
            for x in range(x0, x0 + 148):
                shade = hashlib.md5(b"%d %d %d" % (t, (x - x0) // 2, n if t == 0 else 0)).digest()[(y - y0) % 16]
                ink = 12 < y - y0 < 26 and 10 < x - x0 < 90 and shade > 128
                struct.pack_into("<H", px, (y * 320 + x) * 2, 0x2104 + (shade & 0x18E3) if ink else [0x4DB6, 0x2124][t % 2])
    head = struct.pack("<2sIIIIiiHHIIiiIIIII", b"BM", 66 + len(px), n + 1, 66, 40, 320, -240, 1, 16, 3, len(px), 0, 0, 0, 0, 0xF800, 0x7E0, 0x1F)
    return head + px


def display(port, n, pictures, plugins, start):
    ws = Socket(port, "/device/ws", {"X-CYDM-Id": f"5c013b{n:06x}", "X-CYDM-Token": f"{n:064x}"})
    while True:
        kind, m = ws.receive()
        if kind == 8:
            return
        if kind != 2:
            continue
        head, body = m.split(b"\n", 1)
        q = json.loads(head)
        if "hello" in q:
            continue
        add("requests to displays")
        age = time.time() - start
        frame = int(age / 10)  # something new to see every 10 s
        if q["path"] == "/api/screen.bmp":
            kind, answer = "image/bmp", b"" if q["query"] == f"have={frame % len(pictures) + 1}" else pictures[frame % len(pictures)]
        elif q["path"] == "/api/log":
            kind, answer = "application/json", json.dumps({"next": 1, "lines": ["started"]}).encode()
        else:
            s = {"version": "1.5.1", "id": f"5c013b{n:06x}", "ip": f"192.168.1.{n}", "ssid": "Home", "rssi": -50 - int(age * 7 + n) % 9,
                 "heap": 90000 + int(age * 977) % 9000, "min_heap": 60000, "restart": "power on", "uptime": 5000 + int(age), "active": "clock",
                 "log": 1, "hub": {"url": "http://hub", "status": "Connected"}, "storage": {"card_mb": 0, "limit": 32768},
                 "device": {"name": f"Display {n}", "brightness": 200, "dim": 0, "flip": False, "invert": False, "tz": "UTC0", "autostart": "",
                            "width": 320, "height": 240, "panel": "ILI9341"}, "plugins_rev": "1"}
            if q["query"] != "plugins=1":
                s["plugins"] = plugins
            kind, answer = "application/json", json.dumps(s).encode()
        add("bytes from displays", len(answer))
        ws.send(json.dumps({"id": q["id"], "status": 200, "type": kind}).encode(), 1)
        ws.send(answer)
        ws.send(json.dumps({"id": q["id"], "end": True}).encode(), 1)


def until_the_end(work, *args):
    try:
        work(*args)
    except (OSError, ValueError):
        pass  # the hub was stopped


def browser(port, view, screens, stop):
    """Asks for what app.js asks for, but does not show it."""
    ws = Socket(port, "/live", {"Authorization": "Bearer " + PASSWORD})
    ws.send(json.dumps({"view": view, "parts": True}).encode(), 1)
    ws.send(json.dumps({"screens": screens}).encode(), 1)
    ws.s.settimeout(1)
    raw = ws.f.read

    def read(n, have=b""):
        while len(have) < n:
            try:
                have += ws.s.recv(n - len(have))
            except TimeoutError:
                if stop.is_set():
                    raise EOFError
        return have
    ws.f = type("", (), {"read": staticmethod(read)})
    try:
        while True:
            kind, m = ws.receive()
            if kind == 1 or kind == 2:
                add("bytes of pictures to the browser" if kind == 2 and m[:6] == b"5c013b" else "bytes of pages to the browser", len(m))
    except EOFError:
        ws.s.close()


def used(pid):
    """Milliseconds of processor time, of all threads."""
    return sum(int(open(f"/proc/{pid}/task/{t}/schedstat").read().split()[0]) for t in os.listdir(f"/proc/{pid}/task")) / 1e6


def written(pid):
    return int(next(l for l in open(f"/proc/{pid}/io") if l.startswith("write_bytes")).split()[1])


def measure(program, pictures):
    folder = tempfile.mkdtemp()
    plugins, installed = [], {}
    for f in sorted(os.listdir(PLUGINS))[:8]:
        source = open(os.path.join(PLUGINS, f), "rb").read()
        plugins.append({"id": f[:-4], "hash": hashlib.sha256(source).hexdigest(), "name": f[:-4].title(), "version": "1.0", "description": "A plugin",
                        "error": "", "settings": [], "values": {}, "secrets": []})
        installed[f[:-4]] = 0
    os.mkdir(folder + "/plugins")
    for f in os.listdir(PLUGINS):
        shutil.copy(os.path.join(PLUGINS, f), folder + "/plugins")
    devices = {f"5c013b{n:06x}": {"token_hash": hashlib.sha256(f"{n:064x}".encode()).hexdigest(), "last_seen": 0, "state": {}, "installed": installed,
                                  "remove": []} for n in range(DISPLAYS)}
    json.dump({"devices": devices, "plugins": {}, "firmware": {}}, open(folder + "/hub.json", "w"))
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    hub = subprocess.Popen([os.path.abspath(program)], stdout=subprocess.DEVNULL,
                           env={**os.environ, "HUB_DATA": folder, "HUB_PORT": str(port), "HUB_PASSWORD": PASSWORD})
    results = {}
    try:
        for _ in range(100):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{port}/health")
                break
            except OSError:
                time.sleep(0.1)
        for n in range(DISPLAYS):
            threading.Thread(target=until_the_end, args=(display, port, n, pictures, plugins, time.time()), daemon=True).start()
        time.sleep(5)
        ids = list(devices)
        for name, view, screens in [("No page open", None, {}), ("Displays page", "/", {i: False for i in ids}), ("Page of one display", f"/d/{ids[0]}", {ids[0]: True})]:
            count.clear()
            cpu, disk, stop = used(hub.pid), written(hub.pid), threading.Event()
            page = view and threading.Thread(target=browser, args=(port, view, screens, stop))
            if page:
                page.start()
            time.sleep(SECONDS)
            r = {k: count.get(k, 0) for k in ["requests to displays", "bytes from displays", "bytes of pages to the browser", "bytes of pictures to the browser"]}
            r["ms of processor time"], r["bytes written to disk"] = round(used(hub.pid) - cpu), written(hub.pid) - disk
            results[name] = r
            stop.set()
            if page:
                page.join()
        for path in ["/", f"/d/{ids[0]}", "/plugins", "/style.css", "/app.js"]:
            q = urllib.request.Request(f"http://127.0.0.1:{port}{path}", headers={"Authorization": "Bearer " + PASSWORD, "Accept-Encoding": "gzip"})
            results.setdefault("Loading a page, bytes", {})[path.replace(ids[0], "ID")] = len(urllib.request.urlopen(q).read())
    finally:
        hub.kill()
        hub.wait()
        shutil.rmtree(folder)
    return results


if __name__ == "__main__":
    if not sys.argv[1:]:
        sys.exit(__doc__)
    pictures = [picture(n) for n in range(6)]
    all = [measure(p, pictures) for p in sys.argv[1:]]
    print(f"{DISPLAYS} displays, {SECONDS} s each")
    for part, rows in all[0].items():
        print("\n" + part)
        for row in rows:
            values = [r[part][row] for r in all]
            print(f"  {row:34}" + "".join(f"{v:>12,}" for v in values) + (f"  {values[-1] / values[0] - 1:+.0%}" if len(all) > 1 and values[0] else ""))

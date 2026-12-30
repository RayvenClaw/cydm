-- Copyright (C) 2026 RayvenClaw
-- SPDX-License-Identifier: GPL-3.0-only
-- Runs plugins/*.lua against a fake device. Started by test/plugins.sh.
local real_time, real_date, now = os.time, os.date, nil
os.time = function(t) return t and real_time(t) or now or real_time() end
os.date = function(format, t) return real_date(format or "%c", t or os.time()) end

local widgets, timers, requests, toasts
local KINDS = { "label", "button", "tile", "switch", "slider", "bar", "gauge", "chart", "grid" }
local NAMES = { ink = 1, muted = 1, accent = 1, tile = 1, good = 1, warn = 1, bad = 1, background = 1 }

local function apply(w, t)
  for k, v in pairs(t) do
    if k == "color" then assert(math.type(v) == "integer" or NAMES[v], "color " .. tostring(v)) end
    for _, n in ipairs { "x", "y", "w", "h", "cols", "row_h", "size", "min", "max", "points" } do
      if k == n then assert(type(v) == "number", k) end
    end
    if k == "text" or k == "title" or k == "value" then v = tostring(v) end
    w[k] = v
  end
end

local function load_plugin(id, cfg)
  widgets, timers, requests, toasts = {}, {}, {}, {}
  ui = { width = 320, height = 212, toast = function(t) toasts[#toasts + 1] = t end,
    clear = function() for _, w in ipairs(widgets) do w.gone = true end widgets = {} end }
  for _, kind in ipairs(KINDS) do
    ui[kind] = function(t)
      local w = { kind = kind, pushed = {} }
      function w:set(o) assert(not self.gone, "widget was cleared") apply(self, o) end
      function w:push(v) self.pushed[#self.pushed + 1] = v or false end
      apply(w, t)
      widgets[#widgets + 1] = w
      return w
    end
  end
  local function add(ms, fn) timers[#timers + 1] = { ms = ms, fn = fn } end
  local clock = 0
  timer = { every = add, after = add, ms = function() clock = clock + 30 return clock end }
  local function call(method)
    return function(url, opts, fn) requests[#requests + 1] = { method = method, url = url, opts = opts, fn = fn } end
  end
  http = { get = call "GET", post = call "POST" }
  -- Requests and answers stay Lua tables here; the real encoder is covered by smoke.py.
  json = { encode = function(t) return t end, decode = function(t) return t end }
  wifi = { connected = function() return true end }
  log = function() end
  local p = dofile("plugins/" .. id .. ".lua")
  assert(p.name and p.version and p.description and p.start)
  local values = {}
  for _, s in ipairs(p.settings or {}) do
    values[s.key] = s.default
    if cfg and cfg[s.key] ~= nil then values[s.key] = cfg[s.key] end
  end
  p.start(values)
end

local function answer(status, body)
  local r = assert(table.remove(requests, 1), "no request is waiting")
  r.fn(status, body)
  return r
end

local function find(key, value)
  for _, w in ipairs(widgets) do if w[key] == value then return w end end
  error("no widget with " .. key .. " = " .. value, 2)
end

local function test_unconfigured_plugins_explain_themselves()
  for _, id in ipairs { "weather", "air", "pihole", "services", "uptime", "github", "wake-run", "gitea", "glances", "proxmox-ve",
    "proxmox-bs", "tdarr", "sonarr", "radarr", "predatarr", "unraid" } do
    load_plugin(id)
    assert(#requests == 0, id)
    assert(widgets[#widgets].text:find("Enter"), id)
  end
end

local function test_weather()
  load_plugin("weather", { location = "48.2, -16.37" })
  assert(requests[1].url:find("latitude=48.2&longitude=-16.37&", 1, true))
  answer(200, {
    current = { temperature_2m = 5.0, apparent_temperature = 0.8, relative_humidity_2m = 79, weather_code = 1, wind_speed_10m = 16.0 },
    hourly = { time = { "2026-12-28T01:00", "2026-12-28T02:00", "2026-12-28T03:00" }, temperature_2m = { 5.0, -4.9 },
      precipitation_probability = { 0, 98, 98 } } })
  find("text", "5°")
  find("text", "Mostly clear")
  find("text", "Rain 98 % at 02:00")
  local c = find("kind", "chart")
  assert(c.min == -59 and c.max == 60 and #c.pushed == 3 and c.pushed[3] == false)
  timers[#timers].fn()
  answer(0, "ESP_ERR_HTTP_CONNECT")
  assert(#toasts == 1 and timers[#timers].ms == 60000)
end

local function test_air()
  load_plugin("air", { location = "48.2,16.37" })
  answer(200, { current = { european_aqi = 27, pm2_5 = 8.4, birch_pollen = 12.0, grass_pollen = 3.0 } })
  find("text", "Fair")
  assert(find("title", "Birch").value == "12" and find("title", "Ozone").value == "n/a")
end

local function test_clock()
  local function at(y, mo, d, h, mi) return real_time { year = y, month = mo, day = d, hour = h, min = mi } end  -- TZ is UTC
  local function check(t, london, york)
    now = t
    load_plugin("clock")
    local l, n = find("title", "London").value, find("title", "New York").value
    assert(l == london and n == york, l .. " " .. n)
  end
  check(at(2026, 3, 8, 6, 59), "06:59", "01:59")
  check(at(2026, 3, 8, 7, 0), "07:00", "03:00")
  check(at(2026, 3, 29, 0, 59), "00:59", "20:59")
  check(at(2026, 3, 29, 1, 0), "02:00", "21:00")
  check(at(2026, 10, 25, 0, 59), "01:59", "20:59")
  check(at(2026, 10, 25, 1, 0), "01:00", "21:00")
  check(at(2026, 11, 1, 5, 59), "05:59", "01:59")
  check(at(2026, 11, 1, 6, 0), "06:00", "01:00")
  now = nil
end

local function test_pihole()
  local stats = { queries = { total = 7497, blocked = 3465, percent_blocked = 34.5 }, clients = { active = 9 } }
  load_plugin("pihole", { url = "http://pi/admin/", password = "pw" })
  assert(answer(401, {}).url == "http://pi/api/stats/summary")
  assert(answer(200, { session = { sid = "S1" } }).opts.body.password == "pw")
  assert(answer(200, stats).opts.headers["X-FTL-SID"] == "S1")
  answer(200, { blocking = "enabled" })
  find("value", "34.5 %")
  local b = find("text", "Pause 5 min")
  b.on_click()
  b.on_click()
  assert(#requests == 1)
  local r = answer(200, { blocking = "disabled", timer = 299.6 })
  assert(r.opts.body.blocking == false and r.opts.body.timer == 300)
  assert(b.text == "Paused, 4:59 left. Tap to resume", b.text)
  b.on_click()
  assert(requests[1].opts.body.blocking == true)

  load_plugin("pihole", { url = "http://pi", password = "wrong" })
  answer(401, {})
  answer(401, {})
  timers[1].fn()
  assert(#toasts == 1 and #requests == 0, "must not repeat a rejected login")
end

local function test_services()
  load_plugin("services", { services = "A | http://a/x?y=1\nB|https://b|401\nnonsense\nC | http://c\nD | http://d" })
  assert(#requests == 1 and requests[1].url == "http://a/x?y=1")
  answer(503, "")
  answer(401, "")
  answer(0, "Response is larger than 24 KB")
  answer(0, "ESP_ERR_HTTP_CONNECT")
  local want = { A = { "503", "bad" }, B = { "401", "good" }, C = { "Answers", "good" }, D = { "Down", "bad" } }
  for name, v in pairs(want) do
    local t = find("title", name)
    assert(t.value == v[1] and t.color == v[2], name)
  end
  assert(#timers == 1 and timers[1].ms == 60000)
end

local function test_uptime()
  local online, pings, conn = true, {}, nil
  local function load(endpoints)
    load_plugin("uptime", { endpoints = endpoints })
    wifi.connected = function() return online end
  end
  -- Installed before start(), which already begins to check.
  ping = function(host, fn) pings[#pings + 1] = { host = host, fn = fn } end
  tcp = { connect = function(host, port, on) conn = { host = host, port = port, on = on } end, close = function() end }
  local function pong(ms) table.remove(pings, 1).fn(ms) end
  local function next_timer(ms)
    local t = table.remove(timers)
    assert(t.ms == ms, t.ms)
    t.fn()
  end

  now = 1798459200  -- 2026-12-28 12:00 UTC
  load("Web | https://a/x?y=1\nLogin|http://b|401\nnonsense\nSSH | nas.lan:22\nBad | nas:70000\nBad | nas | 200\nRouter | 192.168.1.1")
  assert(#requests == 1 and requests[1].url == "https://a/x?y=1")
  answer(200, "")
  answer(401, "")
  assert(conn.host == "nas.lan" and conn.port == 22)
  conn.on.on_open()
  find("text", "Checking")
  assert(pings[1].host == "192.168.1.1")
  pong(4)
  find("text", "All 4 up")
  find("text", "since 28 Dec 12:00")
  for _, n in ipairs { "Web", "Login", "SSH", "Router" } do
    assert(find("title", n).value == "100 %" and find("title", n).color == "good", n)
  end

  next_timer(60000)
  answer(503, "")
  assert(find("title", "Web").value == "100 %", "one failure must be checked again first")
  next_timer(1000)
  answer(503, "")
  assert(find("title", "Web").value == "50.0 %" and find("title", "Web").color == "bad")
  find("text", "HTTP 503")
  answer(0, "Not enough memory for https")
  assert(find("title", "Login").value == "100 %", "the display's own trouble must not count")
  find("text", "Not enough memory")
  conn.on.on_close("Could not connect")
  next_timer(1000)
  conn.on.on_open()
  assert(find("title", "SSH").value == "100 %", "a second try that works is no failure")
  online = false
  pong(nil)
  online = true
  next_timer(1000)
  pong(8)
  assert(find("title", "Router").value == "100 %", "lost Wi-Fi must not count")
  find("text", "1 of 4 down")
  assert(find("title", "Web").y < find("title", "Login").y)
  local charts = {}
  for _, c in ipairs(widgets) do if c.kind == "chart" then charts[#charts + 1] = c.pushed end end
  find("text", "30 ms, max 30")
  assert(charts[1][3] == false, "a failure must leave a gap")
  assert(charts[4][1] == 100 and charts[4][2] == 50 and charts[4][3] == 100, "points must be scaled to the highest")

  pings = {}
  load("Host | h")
  pong(nil)
  next_timer(1000)
  pong(nil)
  for _ = 1, 1999 do
    next_timer(60000)
    pong(5)
  end
  assert(find("title", "Host").value == "99.9 %", "must be rounded down")
  assert(#find("kind", "chart").pushed <= 2000 * 60, "a graph must keep 60 points")
  ping, tcp, now = nil, nil, nil
end

local function test_github()
  load_plugin("github", { token = "t", repos = "lvgl/lvgl\na/b.c\nx/gone\nbad line" })
  local r = answer(200, { data = {
    r1 = { stargazerCount = 18230, defaultBranchRef = { target = { statusCheckRollup = { state = "FAILURE" } } } },
    r2 = { stargazerCount = 3, defaultBranchRef = { target = {} } } } })
  assert(r.opts.body.query:find('r2:repository(owner:"a",name:"b.c")', 1, true))
  assert(find("title", "lvgl/lvgl, 18.2k stars").value == "Failed")
  assert(find("title", "a/b.c, 3 stars").value == "No CI")
  assert(find("title", "x/gone").value == "Not found")
end

local function test_wake_run()
  load_plugin("wake-run", { actions = 'PC | http://n/hook\nLamp | http://n/l | {"a":"b|c"}' })
  local pc, lamp = find("value", "PC"), find("value", "Lamp")
  pc.on_click()
  pc.on_click()
  assert(#requests == 1 and requests[1].method == "POST" and not requests[1].opts.body)
  answer(204, "")
  assert(pc.title == "Done")
  lamp.on_click()
  assert(answer(500, "").opts.body == '{"a":"b|c"}')
  assert(lamp.title == "Failed" and #toasts == 1)
end

local function test_2048()
  local random = math.random
  math.random = function() return 1 end  -- always a 2 in the first empty cell
  load_plugin("2048")
  local function board()
    local t = {}
    for i = 1, 16 do t[i] = widgets[i].text == "" and "." or widgets[i].text end
    return table.concat(t, " ")
  end
  local left, right, down = find("text", "\u{F053}"), find("text", "\u{F054}"), find("text", "\u{F078}")
  assert(board() == "2 2 . . . . . . . . . . . . . .", board())
  left.on_click()
  assert(board() == "4 2 . . . . . . . . . . . . . .", board())
  assert(widgets[17].text == "4")
  left.on_click()
  assert(board() == "4 2 . . . . . . . . . . . . . .", "a move that changes nothing must not add a tile")
  right.on_click()
  assert(board() == "2 . 4 2 . . . . . . . . . . . .", board())
  left.on_click()
  assert(board() == "2 4 2 2 . . . . . . . . . . . .", board())
  left.on_click()
  assert(board() == "2 4 4 2 . . . . . . . . . . . .", "a merged tile must not merge again: " .. board())
  down.on_click()
  assert(board() == "2 . . . . . . . . . . . 2 4 4 2", board())
  math.random = random
  for _ = 1, 5000 do
    if #toasts > 0 then break end
    widgets[17 + math.random(4)].on_click()
  end
  assert(#toasts == 1 and not board():find("%."), "a random game must end on a full board")
end

local function test_tictactoe()
  for _ = 1, 200 do
    load_plugin("tictactoe")
    local new = find("text", "New game")
    for _ = 1, 4 do
      local moves = 0
      while widgets[1].text == "You are X" do
        widgets[2 + 2 * math.random(9) - 1].on_click()
        moves = moves + 1
        assert(moves < 1000, "the game never ends")
      end
      local n = { X = 0, O = 0 }
      for i = 1, 9 do
        local t = widgets[2 + 2 * i].text
        if t ~= "" then n[t] = n[t] + 1 end
      end
      assert(math.abs(n.X - n.O) <= 1, "turns must alternate")
      new.on_click()
    end
  end
end

local function test_gitea()
  load_plugin("gitea", { url = "https://git/", token = "t", repos = "a/b\na/none\na/gone" })
  assert(answer(200, { open_pr_counter = 2, open_issues_count = 5, default_branch = "feat/x" }).opts.headers.Authorization == "token t")
  assert(answer(200, '{"state":"failure","sha":"1","total_count":2,"statuses":[{"status":"success"}]}').url
    == "https://git/api/v1/repos/a/b/commits/feat%2Fx/status")
  assert(find("title", "a/b, 2 PRs, 5 issues").value == "Failed")
  answer(200, { default_branch = "main" })
  answer(200, '{"state":"pending","sha":"1","total_count":0,"statuses":null}')
  assert(find("title", "a/none, 0 PRs, 0 issues").value == "No CI")
  answer(404, "")
  assert(find("title", "a/gone").value == "Not found")
end

local function test_glances()
  local fs = { { mnt_point = "/", percent = 11.0 }, { mnt_point = "/mnt/tank", percent = 91.5 } }
  local sensors = { { label = "Fan", unit = "R", value = 900 }, { label = "CPU", unit = "C", value = 61 }, { label = "HDD", unit = "C", value = "SLP" } }
  load_plugin("glances", { url = "http://s:61208" })
  assert(answer(200, '{"cpu": 10.1, "cpu_hz": 4.0, "mem": 60.6, "percpu": [{"cpu_number": 0}]}').url == "http://s:61208/api/4/quicklook")
  answer(200, fs)
  answer(200, sensors)
  answer(200, '"6 days, 1:44:05"')
  assert(widgets[1].value == "10.1" and widgets[3].value == "60.6" and widgets[5].value == "91.5" and widgets[5].color == "bad")
  find("text", "tank")
  assert(find("title", "CPU").value == "61 °C")
  find("value", "6 d 1 h")

  load_plugin("glances", { url = "http://s:61208" })
  answer(404, "")
  assert(answer(200, '{"_levels":{"cpu":{"level":"ok"}},"cpu":6.2,"mem":50}').url == "http://s:61208/api/5/quicklook")
  answer(200, { data = fs })
  answer(200, { data = sensors })
  answer(200, '{"_levels":{},"seconds":7500}')
  assert(widgets[1].value == "6.2")
  find("value", "2 h 5 min")
end

local function test_proxmox_ve()
  local ca = "-----BEGIN CERTIFICATE-----\nx\n-----END CERTIFICATE-----"
  load_plugin("proxmox-ve", { url = "https://p:8006/", token = "u@pam!c=s", ca = ca })
  local r = answer(200, '{"data":[{"node":"pve1","status":"online","cpu":0.123,"maxcpu":8,"mem":95,"maxmem":100,"type":"node"},{"node":"pve2","status":"offline"}]}')
  assert(r.opts.ca == ca and r.opts.headers.Authorization == "PVEAPIToken=u@pam!c=s")
  answer(200, '{"data":[{"storage":"nas","shared":1,"node":"pve1","status":"available","disk":10,"maxdisk":100},'
    .. '{"storage":"nas","shared":1,"node":"pve2","status":"available","disk":10,"maxdisk":100},'
    .. '{"storage":"local","shared":0,"node":"pve1","status":"available","disk":85,"maxdisk":100}]}')
  local guests = '{"vmid":200,"name":"db","status":"stopped"},{"vmid":9000,"name":"tpl","template":1,"status":"stopped"}'
  answer(200, '{"data":[' .. guests .. ',{"vmid":101,"name":"web","status":"running","cpu":0.03,"mem":1288490189,"maxmem":9}]}')
  local n = find("title", "pve1, RAM 95 %")
  assert(n.value == "CPU 12 %" and n.color == "bad" and find("title", "pve2").value == "Offline")
  assert(find("title", "nas").value == "10 % full" and find("title", "local on pve1").color == "warn")
  assert(#widgets == 7 and widgets[6].title == "101 web" and widgets[6].value == "3 %, 1.2 GB")
  assert(widgets[7].title == "200 db" and widgets[7].value == "Stopped")
  timers[#timers].fn()
  for _ = 1, 3 do answer(200, '{"data":[]}') end
  assert(widgets[2].title == "Token has no access" and widgets[3].hidden)
end

local function test_proxmox_bs()
  now = 1800000000
  local function task(kind, start, status)
    return string.format('{"upid":"UPID:x:","worker_type":"%s","starttime":%d%s}', kind, start, status and ',"status":"' .. status .. '"' or "")
  end
  load_plugin("proxmox-bs", { url = "https://b:8007", token = "u@pbs!c:s" })
  assert(not requests[1].opts.ca)
  answer(200, '{"data":[' .. table.concat({ task("backup", now - 60), task("backup", now - 3600, "connection lost"),
    task("backup", now - 7200, "OK"), task("backup", now - 90000, "OK") }, ",") .. "]}")
  assert(answer(200, '{"data":[' .. task("backup", now - 3600, "connection lost") .. "," .. task("verify", now - 9, "WARNINGS: 1") .. "]}")
    .url:find("since=1799913600", 1, true))
  answer(403, "")
  answer(200, { data = { { store = "main", used = 85, total = 100, ["estimated-full-date"] = now + 10 * 86400 }, { store = "usb", error = "gone" } } })
  assert(find("title", "Last good backup").value == "2 h ago" and not find("title", "Last good backup").active)
  assert(find("title", "Backups, 24 h").value == "3" and find("title", "Failed tasks, 24 h").value == "1, backup")
  assert(find("title", "main, full in 10 d").value == "85 % full" and find("title", "usb").value == "Unavailable")
  timers[#timers].fn()
  answer(200, '{"data":[' .. task("backup", now - 200000, "OK") .. "]}")
  assert(find("title", "Last good backup").color == "bad", "an old backup must stand out")
  now = nil
end

local function test_tdarr()
  load_plugin("tdarr", { url = "http://t:8265" })
  answer(200, '{"_id":"statistics","sizeDiff":1234.5,"table1Count":9,"table1ViewableCount":7,"table3Count":"2","table4Count":3,"table6Count":0}')
  answer(200, { n1 = { nodeName = "gpu", workers = { a = { file = "/media/tv/Show.mkv", percentage = 42.4, fps = 118, ETA = "0:10:00" }, b = { file = "" } } } })
  assert(find("title", "Queue").value == "10" and find("title", "Errors").value == "2" and find("title", "Saved").value == "1.2 TB")
  assert(find("title", "gpu, 42 %, 118 fps, 0:10:00 left").value == "Show.mkv")
  timers[#timers].fn()
  answer(200, "{}")
  answer(200, {})
  find("value", "Idle")
end

local function test_unraid()
  now = 1798459200  -- 2026-12-28 12:00 UTC
  local function kinds() local t = {} for _, r in ipairs(requests) do t[#t + 1] = r.opts.body.query:match("%a+") end return table.concat(t, " ") end
  local function stats(cpu) return { data = { metrics = { cpu = { percentTotal = cpu }, memory = { percentTotal = 61.5 } }, info = { os = { uptime = "2026-12-25T09:30:00.000Z" } } } } end
  local denied = { errors = { { message = "Forbidden resource" } } }
  load_plugin("unraid", { url = "http://tower/graphql/", key = "k", ca = "-----BEGIN PRIVATE KEY-----x\n-----BEGIN CERTIFICATE-----\ny\n-----END CERTIFICATE-----\n" })
  assert(kinds() == "metrics")
  local r = answer(200, stats(23.4))
  assert(r.method == "POST" and r.url == "http://tower/graphql" and r.opts.headers["x-api-key"] == "k")
  assert(r.opts.ca == "-----BEGIN CERTIFICATE-----\ny\n-----END CERTIFICATE-----", "only the certificate")
  answer(200, { data = { array = { state = "STARTED", capacity = { kilobytes = { free = "10000000000", used = "30000000000", total = "40000000000" } },
    parityCheckStatus = { status = "NEVER_RUN" }, parities = { { name = "parity", status = "DISK_OK", temp = 38, rotational = true }, { name = "parity2", status = "DISK_NP" } },
    disks = { { name = "disk1", status = "DISK_OK", temp = 47, rotational = true }, { name = "disk2", status = "DISK_OK" } },
    caches = { { name = "cache", status = "DISK_OK", temp = 52, rotational = false, fsSize = 1000000000, fsFree = 200000000 }, { name = "cache2", status = "DISK_OK" } } } } })
  answer(200, { data = { docker = { containers = { { state = "RUNNING" }, { state = "EXITED" }, { state = "RUNNING" } } } } })
  answer(200, denied)
  answer(200, { data = { notifications = { overview = { unread = { alert = 0, warning = 1, total = 3 } } } } })
  assert(widgets[1].value == "23.4" and widgets[3].value == "61.5" and widgets[5].value == "75.0" and widgets[5].color == "warn")
  assert(find("title", "Uptime").value == "3 d 2 h" and find("title", "Array").value == "Started")
  assert(find("title", "Free of 41.0 TB").value == "10.2 TB" and find("title", "Disks").value == "5 OK")
  local hot = find("title", "Temperature, disk1")
  assert(hot.value == "47 °C" and hot.color == "warn", "a hard disk is hot sooner than an SSD")
  assert(find("title", "Pool cache").value == "80 % full" and find("title", "Pool cache").color == "warn")
  assert(find("title", "Containers").value == "2 of 3 running" and find("title", "VMs").hidden)
  assert(find("title", "Notifications").value == "3 unread" and find("title", "Notifications").color == "warn")
  assert(#toasts == 0 and timers[#timers].ms == 10000)

  timers[#timers].fn()
  answer(200, stats(5))
  answer(200, { data = { array = { state = "STARTED", capacity = { kilobytes = { free = 0, used = 0, total = 0 } },
    parityCheckStatus = { status = "RUNNING", progress = 42 },
    disks = { { name = "disk1", status = "DISK_OK", numErrors = 3 }, { name = "disk2", status = "DISK_DSBL" } },
    caches = { { name = "tank", status = "DISK_OK", fsSize = 100, fsFree = 5 } } } } })
  assert(find("title", "Parity check").value == "42 %" and find("title", "2 of 3 disks").value == "disk2: Disabled")
  assert(find("title", "2 of 3 disks").color == "bad" and find("title", "Disk temperature").value == "All asleep")
  assert(find("title", "Pool tank").value == "95 % full" and widgets[5].value == "95.0" and widgets[6].text == "Pool")
  answer(0, "ESP_ERR_HTTP_CONNECT")
  assert(#toasts == 1 and timers[#timers].ms == 15000 and not find("title", "Containers").hidden, "an outage must not look like missing access")

  for status, want in pairs { [302] = "https://", [401] = "key rejected", [404] = "7.2", [200] = "Forbidden" } do
    load_plugin("unraid", { url = "http://tower", key = "k" })
    answer(status, status == 200 and denied or "<html>")
    assert(toasts[1]:find(want, 1, true) and #requests == 0, toasts[1])
  end
  now = nil
end

local function test_sonarr_and_radarr()
  local function body(id)
    local f = assert(io.open("plugins/" .. id .. ".lua"))
    local text = f:read("a")
    f:close()
    return text:sub(text:find("\n}\n", 1, true), -1)
  end
  assert(body("sonarr") == body("radarr"), "sonarr.lua and radarr.lua may only differ in their APP table")
  now = 1798459200  -- 2026-12-28 12:00 UTC
  load_plugin("sonarr", { url = "http://s:8989", key = "k" })
  local r = answer(200, { totalRecords = 9, records = {
    { title = "Show.S01", downloadId = "A", size = 100, sizeleft = 25, status = "downloading", timeleft = "00:12:33", trackedDownloadStatus = "ok" },
    { title = "Show.S01", downloadId = "A" },
    { title = "Other", downloadId = "B", size = 5, sizeleft = 0, status = "completed", trackedDownloadState = "importPending", trackedDownloadStatus = "warning" } } })
  assert(r.opts.headers["X-Api-Key"] == "k")
  answer(200, '{"page":1,"totalRecords":37,"records":[{}]}')
  answer(200, { { type = "warning", message = "Indexer down" } })
  answer(200, "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20261230T200000Z\r\nSUMMARY:Later\r\nEND:VEVENT\r\n"
    .. "BEGIN:VEVENT\r\nDESCRIPTION:x\r\nDTSTART:20261229T200000Z\r\nSUMMARY:Law\\, Order - 1x02 - A long\r\n  title\r\nEND:VEVENT\r\n"
    .. "BEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20261228\r\nSUMMARY:Today\r\nEND:VEVENT\r\n"
    .. "BEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20250101\r\nSUMMARY:Old\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n")
  assert(find("title", "Queue").value == "9" and find("title", "Missing").value == "37" and find("title", "Health").value == "1")
  local rows = {}
  for i = 6, #widgets do rows[#rows + 1] = widgets[i].title .. "|" .. widgets[i].value end
  local got = table.concat(rows, "\n")
  assert(got == "Downloading, 75 %, 00:12:33 left|Show.S01\nImporting, 100 %|Other\nHealth|Indexer down\n"
    .. "Mon 28 Dec|Today\nTue 29 Dec, 20:00|Law, Order - 1x02 - A long title\nWed 30 Dec, 20:00|Later", got)
  now = nil
end

local function test_predatarr()
  local ca = "-----BEGIN CERTIFICATE-----\nx\n-----END CERTIFICATE-----"
  local function point(ok, below, missing) return string.format('{"ok":%d,"violation":%d,"missing":%d}', ok, below, missing) end
  local function compliance(points)
    return '{"days":["2026-12-28"],"total":{"id":null,"name":"All","points":[null,' .. points .. ']},"instances":[{"id":1,"name":"Movies","points":['
      .. point(1, 99, 0) .. ']}],"targets":[],"marks":[]}'
  end
  local function instance(name, used) return { name = name, hunt = { units_last_day = used, daily_cap = 200 } } end
  local stats = { { instance_id = 1, statuses = { ok = 900, violation = 80, missing = 20, ignored = 5000 } },
    { instance_id = 2, statuses = { ok = 99, violation = 1 } }, { instance_id = 3, statuses = { unknown = 4 } } }
  load_plugin("predatarr", { url = "https://p:9797/", key = "pdt_1", ca = ca })
  local r = answer(200, stats)
  assert(r.url == "https://p:9797/api/v1/stats" and r.opts.headers["X-Api-Key"] == "pdt_1" and r.opts.ca == ca)
  assert(answer(200, { proposed = 3, no_progress = 0 }).url == "https://p:9797/api/v1/queue/pending")
  assert(answer(200, compliance(point(0, 0, 0) .. "," .. point(85, 15, 0) .. "," .. point(999, 81, 20))).url:find("compliance?days=30", 1, true))
  answer(200, { { severity = "error", kind = "indexer_disabled", subject = "100%s", page = "indexers" }, { severity = "warning", kind = "brand_new", page = "x" } })
  assert(answer(200, instance("Movies", 12)).url == "https://p:9797/api/v1/instances/1")
  answer(200, instance("Series", 0))
  answer(200, instance("New", 0))
  assert(find("title", "On target").value == "91 %" and find("title", "To fix").value == "101")
  local approve = find("title", "To approve")
  assert(approve.value == "3" and approve.active)
  local c = find("kind", "chart")
  assert(c.min == 800 and c.max == 1000 and #c.pushed == 30 and c.pushed[28] == false and c.pushed[29] == 850)
  find("text", "On target, last 30 days: 85.0 % to 90.8 %")
  assert(find("title", "Error").value == "100%s refused the login" and find("title", "Error").color == "bad")
  assert(find("title", "Warning").value == "brand new")
  assert(find("title", "Movies, 12 of 200 searches in 24 h").value == "90 %, 100 to fix")
  assert(find("title", "Series, 0 of 200 searches in 24 h").value == "99 %, 1 to fix")
  assert(find("title", "New, 0 of 200 searches in 24 h").value == "Nothing to judge yet")

  assert(timers[#timers].ms == 60000)
  timers[#timers].fn()
  answer(200, stats)
  answer(200, { proposed = 0, no_progress = 0 })
  answer(200, compliance(point(75, 25, 0)))
  answer(200, {})
  answer(500, "")
  answer(200, instance("Series", 0))
  answer(200, instance("New", 0))
  assert(not approve.active and c.hidden, "a chart cannot show a value below its range")
  assert(widgets[#widgets].kind == "chart" and widgets[#widgets].min == 700)
  assert(toasts[1] == "predatarr: HTTP 500" and timers[#timers].ms == 60000)

  load_plugin("predatarr", { url = "https://p:9797", key = "wrong" })
  assert(not requests[1].opts.ca)
  answer(401, "")
  assert(toasts[1]:find("API key rejected", 1, true) and #requests == 0 and timers[1].ms == 15000)
end

-- Lua's own integers are enough: they wrap at 32 bits here as on the display.
local function sha(text)
  local k, h = {}, {}
  local K = "428a2f9871374491b5c0fbcfe9b5dba53956c25b59f111f1923f82a4ab1c5ed5d807aa9812835b01243185be550c7dc372be5d7480deb1fe9bdc06a7c19bf174"
    .. "e49b69c1efbe47860fc19dc6240ca1cc2de92c6f4a7484aa5cb0a9dc76f988da983e5152a831c66db00327c8bf597fc7c6e00bf3d5a7914706ca635114292967"
    .. "27b70a852e1b21384d2c6dfc53380d13650a7354766a0abb81c2c92e92722c85a2bfe8a1a81a664bc24b8b70c76c51a3d192e819d6990624f40e3585106aa070"
    .. "19a4c1161e376c082748774c34b0bcb5391c0cb34ed8aa4a5b9cca4f682e6ff3748f82ee78a5636f84c878148cc7020890befffaa4506cebbef9a3f7c67178f2"
  for x in K:gmatch("%x%x%x%x%x%x%x%x") do k[#k + 1] = (tonumber(x:sub(1, 4), 16) << 16) | tonumber(x:sub(5), 16) end
  for x in ("6a09e667bb67ae853c6ef372a54ff53a510e527f9b05688c1f83d9ab5be0cd19"):gmatch("%x%x%x%x%x%x%x%x") do
    h[#h + 1] = (tonumber(x:sub(1, 4), 16) << 16) | tonumber(x:sub(5), 16)
  end
  local function rot(x, c) return (x >> c) | (x << (32 - c)) end
  local data = text .. "\x80" .. ("\0"):rep((55 - #text) % 64) .. string.pack(">I4I4", 0, #text * 8)
  for at = 1, #data, 64 do
    local w = { string.unpack(">" .. ("i4"):rep(16), data, at) }
    for i = 17, 64 do
      local a, b = w[i - 15], w[i - 2]
      w[i] = w[i - 16] + (rot(a, 7) ~ rot(a, 18) ~ (a >> 3)) + w[i - 7] + (rot(b, 17) ~ rot(b, 19) ~ (b >> 10))
    end
    local a, b, c, d, e, f, g, x = table.unpack(h)
    for i = 1, 64 do
      local t = x + (rot(e, 6) ~ rot(e, 11) ~ rot(e, 25)) + ((e & f) ~ (~e & g)) + k[i] + w[i]
      local u = (rot(a, 2) ~ rot(a, 13) ~ rot(a, 22)) + ((a & b) ~ (a & c) ~ (b & c))
      a, b, c, d, e, f, g, x = t + u, a, b, c, d + t, e, f, g
    end
    for i, v in ipairs { a, b, c, d, e, f, g, x } do h[i] = h[i] + v end
  end
  return string.pack(">" .. ("i4"):rep(8), table.unpack(h))
end

local function test_nerdminer()
  local sent, pool, header, share = {}, nil, nil, nil
  sha256 = sha
  tcp = { connect = function(host, port, on) assert(host == "public-pool.io" and port == 3333) pool = on end, send = function() return true end, close = function() end }
  miner = { start = function(h, d, fn) assert(d == 0.5) header, share = h, fn end, stop = function() end, stats = function() return 5000, 0.25 end }
  load_plugin("nerdminer")
  assert(not pool, "no address, no connection")
  load_plugin("nerdminer", { address = " bc1abc ", worker = ".desk" })
  json.encode = function(t) sent[#sent + 1] = t return "" end
  pool.on_open()
  assert(sent[1].method == "mining.subscribe")
  pool.on_line { id = sent[1].id, result = { {}, "ffff001d", 4 } }
  assert(sent[2].method == "mining.authorize" and sent[2].params[1] == "bc1abc.desk")
  pool.on_line { id = sent[2].id, result = true }
  pool.on_line { method = "mining.set_difficulty", params = { 0.5 } }
  local bytes = function(t) return (t:gsub("%x%x", function(b) return string.char(tonumber(b, 16)) end)) end
  pool.on_line { method = "mining.notify", params = { "job1", ("01020304"):rep(8), "aa", "bb", { ("cd"):rep(32) }, "00000001", "1d00ffff", "495fab29", true } }
  local root = sha(sha(sha(sha(bytes "aaffff001d00000001bb")) .. ("\xcd"):rep(32)))
  assert(header == "\1\0\0\0" .. ("\4\3\2\1"):rep(8) .. root .. bytes "29ab5f49ffff001d00000000")
  -- The first Bitcoin block shows that the hash used here, and so the test, is right.
  local genesis = bytes("01000000" .. ("00"):rep(32) .. "3ba3edfd7a7b12b27ac72c3e67768f617fc81bc3888a51323a9fb8aa4b1e5e4a29ab5f49ffff001d1dac2b7c")
  assert(sha(sha(genesis)):sub(-5) == ("\0"):rep(5) and sha(sha(genesis)):sub(1, 4) == "\x6f\xe2\x8c\x0a")
  share(-1)
  local s = sent[#sent]
  assert(s.method == "mining.submit" and table.concat(s.params, ",") == "bc1abc.desk,job1,00000001,495fab29,ffffffff", table.concat(s.params, ","))
  pool.on_line { id = s.id, result = true }
  assert(find("title", "Shares").value == "1" and find("title", "Templates").value == "1")
  pool.on_close("gone")
  assert(find("text", "Pool offline, trying again") and timers[#timers].ms == 15000)
  pool, sent = nil, {}
  timers[#timers].fn()
  assert(pool, "connects again")
end

for name, test in pairs { nerdminer = test_nerdminer, unconfigured = test_unconfigured_plugins_explain_themselves, weather = test_weather, air = test_air,
  clock = test_clock, pihole = test_pihole, services = test_services, uptime = test_uptime, github = test_github, wake_run = test_wake_run,
  ["2048"] = test_2048, tictactoe = test_tictactoe,
  gitea = test_gitea, glances = test_glances, proxmox_ve = test_proxmox_ve, proxmox_bs = test_proxmox_bs, tdarr = test_tdarr,
  arr = test_sonarr_and_radarr, predatarr = test_predatarr, unraid = test_unraid } do
  test()
  print("ok  ", name)
end

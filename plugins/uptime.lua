-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local POINTS = 60  -- checks in a graph

-- "https://..." is a web page, "host:port" a port and "host" a ping.
local function parse(line)
  local name, target, want = line:match("^%s*(.-)%s*|%s*([^%s|]+)%s*|?%s*(%d*)%s*$")
  if not name then return end
  if target:find("^https?://.") then return { name = name, url = target, want = tonumber(want) } end
  if want ~= "" then return end
  local host, port = target:match("^([%w._-]+):(%d+)$")
  port = tonumber(port)
  if port and port > 0 and port < 65536 then return { name = name, host = host, port = port } end
  if target:find("^[%w._-]+$") then return { name = name, host = target } end
end

local function start(cfg)
  local list = {}
  for line in cfg.endpoints:gmatch("[^\r\n]+") do
    local e = parse(line)
    -- ponytail: 10 rows of 3.5 KB, more would leave too little memory for https; page through them if someone has more.
    if e and #list < 10 then
      list[#list + 1] = e
    elseif line:match("%S") then
      log((e and "Skipped, more than 10 endpoints: " or "Skipped, not an endpoint: ") .. line)
    end
  end
  local w = ui.width
  if #list == 0 then
    ui.label { x = 12, y = 20, w = w - 24, size = 20, text = "Enter your endpoints in the web GUI" }
    return
  end

  local summary = ui.label { x = 12, y = 5, w = w - 174, size = 20, text = "Checking" }
  local since = ui.label { x = w - 162, y = 9, w = 150, size = 14, align = "right", color = "muted", text = "" }
  local split = w * 44 // 100
  for _, e in ipairs(list) do
    e.up, e.total, e.samples = 0, 0, {}
    e.tile = ui.tile { x = 6, w = split - 6, h = 58, title = e.name, value = "..." }
    e.last = ui.label { x = split + 8, w = w - split - 16, size = 14, color = "muted", text = "" }
    e.chart = ui.chart { x = split + 6, w = w - split - 12, h = 40, points = POINTS, min = 0, max = 110 }
  end

  -- What is down comes first, so nobody has to scroll to find it.
  local function arrange()
    local y, down = 34, 0
    for _, state in ipairs { true, false } do
      for _, e in ipairs(list) do
        if (e.down or false) == state then
          e.tile:set { y = y }
          e.last:set { y = y }
          e.chart:set { y = y + 18 }
          y = y + 64
          if state then down = down + 1 end
        end
      end
    end
    return down
  end
  arrange()

  -- os.clock loses its milliseconds after a day, but firmware up to 1.6 has nothing better.
  local clock = timer.ms or function() return math.floor(os.clock() * 1000) end

  -- Calls done(ms), done(nil, why), or done() if this display is the reason that there is no result.
  local function probe(e, done)
    local began = clock()
    if e.url then
      http.get(e.url, {}, function(status, body)
        local ms = clock() - began
        if status ~= 0 then
          local up = status >= 200 and status < 400
          if e.want then up = status == e.want end
          return done(up and ms or nil, "HTTP " .. status)
        end
        -- The firmware drops the status of a page over 24 KB, but the server did answer.
        if body:find("larger than", 1, true) then return done(not e.want and ms or nil, "Page too big") end
        log(e.url .. ": " .. body)
        done(nil, not body:find("[Mm]emory") and "No answer" or nil)
      end)
    elseif e.port then
      tcp.connect(e.host, e.port, {
        on_open = function()
          tcp.close()
          done(clock() - began)
        end,
        on_line = function() end,
        on_close = function() done(nil, "No connection") end,
      })
    else
      ping(e.host, function(ms) done(ms, "No reply") end)
    end
  end

  local function draw(e, ms, why)
    -- Rounded down, so that 100 % means not one failure.
    local value = e.up == e.total and "100 %" or string.format("%.1f %%", e.up * 1000 // e.total / 10)
    e.tile:set { value = value, active = true, color = ms and "good" or "bad" }
    local peak = 0
    for _, s in ipairs(e.samples) do peak = math.max(peak, s or 0) end
    e.last:set { text = ms and string.format("%d ms, max %d", ms, peak) or why, color = ms and "muted" or "bad" }
    -- A chart keeps its scale, so all points are drawn again in percent of the highest one.
    for _, s in ipairs(e.samples) do e.chart:push(s and 100 * s / math.max(peak, 1) or nil) end

    local down = arrange()
    if list[#list].total > 0 then
      summary:set { text = down == 0 and "All " .. #list .. " up" or down .. " of " .. #list .. " down", color = down == 0 and "good" or "bad" }
    end
  end

  local begun
  -- One at a time: only eight requests fit in the queue, and there is only one connection.
  local function check(i, again)
    if not wifi.connected() then return timer.after(1000, function() check(i) end) end
    local e = list[i]
    if not e then return timer.after(math.max(cfg.interval_s, 5) * 1000, function() check(1) end) end
    probe(e, function(ms, why)
      if not ms then
        if not why then
          e.last:set { text = "Not enough memory", color = "warn" }
          return check(i + 1)
        end
        if not wifi.connected() then return check(i) end
        -- One lost packet is not an outage.
        if not again then return timer.after(1000, function() check(i, true) end) end
      end
      if not begun and os.time() > 1700000000 then
        begun = true
        since:set { text = os.date("since %d %b %H:%M") }
      end
      e.total, e.up, e.down = e.total + 1, e.up + (ms and 1 or 0), not ms
      e.samples[#e.samples + 1] = ms or false
      if #e.samples > POINTS then table.remove(e.samples, 1) end
      draw(e, ms, why)
      check(i + 1)
    end)
  end
  check(1)
end

return {
  name = "Uptime",
  version = "1.0",
  description = "Uptime and response times of web pages, ports and hosts, checked by the display itself",
  settings = {
    { key = "endpoints", label = "Endpoints, one per line: name | https://... | optional expected status (otherwise 200 to 399), "
      .. "name | host:port, or name | host for a ping", type = "lines", default = "" },
    { key = "interval_s", label = "Seconds between rounds", type = "number", default = 60 },
  },
  start = start,
}

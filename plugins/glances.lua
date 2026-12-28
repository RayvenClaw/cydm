-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local function level(v) return v >= 90 and "bad" or v >= 75 and "warn" or "good" end

local function start(cfg)
  if cfg.url == "" then
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Enter the Glances URL in the web GUI" }
    return
  end
  local base = cfg.url:gsub("/+$", "")
  local column = ui.width // 3
  local function gauge(i, name)
    local x = (i - 1) * column
    return { dial = ui.gauge { x = x + (column - 90) // 2, y = 8, w = 90, h = 90 },
      name = ui.label { x = x, y = 100, w = column, size = 14, align = "center", color = "muted", text = name } }
  end
  local cpu, ram, disk = gauge(1, "CPU"), gauge(2, "RAM"), gauge(3, "Disk")
  local grid = ui.grid { y = 122, cols = 2, row_h = 68 }
  local heat = ui.tile { parent = grid, title = "Temperature", value = "..." }
  local up = ui.tile { parent = grid, title = "Uptime", value = "..." }
  local api = 4

  local function show(g, v)
    if v then g.dial:set { value = v, color = level(v) } end
  end

  local STEPS = {
    -- Not decoded: the per-core list of a big server would not fit in memory.
    { "quicklook", function(text)
      show(cpu, tonumber(text:match('"cpu":%s*([%d.]+)')))
      show(ram, tonumber(text:match('"mem":%s*([%d.]+)')))
    end },
    { "fs", function(text)
      local d, full = json.decode(text), nil
      for _, f in ipairs(d.data or d) do
        if f.percent and (not full or f.percent > full.percent) then full = f end
      end
      if full then
        show(disk, full.percent)
        disk.name:set { text = full.mnt_point:match("[^/]+$") or "Disk /" }
      end
    end },
    { "sensors", function(text)
      local d, hot = json.decode(text), nil
      for _, s in ipairs(d.data or d) do
        if s.unit == "C" and type(s.value) == "number" and (not hot or s.value > hot.value) then hot = s end
      end
      heat:set { title = hot and hot.label or "Temperature", value = hot and string.format("%.0f °C", hot.value) or "No sensor" }
    end },
    { "uptime", function(text)
      local days, hours, minutes
      local seconds = tonumber(text:match('"seconds":%s*(%d+)'))
      if seconds then
        days, hours, minutes = seconds // 86400, seconds // 3600 % 24, seconds // 60 % 60
      else
        days = tonumber(text:match("(%d+) day")) or 0
        hours, minutes = text:match("(%d+):(%d+):%d+")
      end
      if hours then up:set { value = days > 0 and days .. " d " .. hours .. " h" or hours .. " h " .. minutes .. " min" } end
    end },
  }

  local function step(i)
    if not wifi.connected() then return timer.after(1000, function() step(i) end) end
    local s = STEPS[i]
    if not s then return timer.after(math.max(cfg.interval_s, 2) * 1000, function() step(1) end) end
    http.get(base .. "/api/" .. api .. "/" .. s[1], {}, function(status, text)
      if status == 404 and i == 1 and api == 4 then
        api = 5
        return step(1)
      end
      if status == 200 then
        s[2](text)
      elseif i == 1 then
        api = 4
        ui.toast("Glances: " .. (status == 0 and text or "HTTP " .. status))
        return timer.after(10000, function() step(1) end)
      end
      step(i + 1)
    end)
  end
  step(1)
end

return {
  name = "Server stats",
  version = "1.0",
  description = "CPU, RAM, fullest disk, hottest sensor and uptime from Glances 4 or newer, started with glances -w",
  settings = {
    { key = "url", label = "Glances URL, for example http://192.168.1.10:61208", type = "text", default = "" },
    { key = "interval_s", label = "Seconds between updates", type = "number", default = 5 },
  },
  start = start,
}

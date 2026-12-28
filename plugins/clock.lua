-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
-- Is d past the nth Sunday (5 = last) of its month at that hour? March and October have 31 days.
local function past(d, nth, hour)
  local day = (d.day - d.wday) % 7 + 1 + 7 * (nth - 1)
  if day > 31 then day = day - 7 end
  return d.day > day or d.day == day and d.hour >= hour
end

-- Lua only knows the device's own time zone, so the summer time rules live here.
local SUMMER = {
  eu = function(utc)
    local d = os.date("!*t", utc)
    return d.month > 3 and d.month < 10 or d.month == 3 and past(d, 5, 1) or d.month == 10 and not past(d, 5, 1)
  end,
  us = function(utc, offset)
    local d = os.date("!*t", utc + offset)
    return d.month > 3 and d.month < 11 or d.month == 3 and past(d, 2, 2) or d.month == 11 and not past(d, 1, 1)
  end,
}

local function start(cfg)
  local w = ui.width
  local time = ui.label { x = 0, y = 8, w = w, size = 48, align = "center", text = "--:--" }
  local date = ui.label { x = 0, y = 66, w = w, size = 20, align = "center", text = "Waiting for the time" }
  local week = ui.label { x = 0, y = 94, w = w, size = 14, align = "center", color = "muted", text = "" }
  local grid = ui.grid { y = 126, cols = 3, row_h = 68 }
  local zones = {}
  for line in cfg.zones:gmatch("[^\r\n]+") do
    local name, hours, rule = line:match("^%s*(.-)%s*|%s*([+-]?[%d.]+)%s*|?%s*(%a*)%s*$")
    if name and tonumber(hours) and (rule == "" or SUMMER[rule]) then
      zones[#zones + 1] = { offset = math.floor(tonumber(hours) * 3600), summer = SUMMER[rule],
        tile = ui.tile { parent = grid, title = name, value = "--:--" } }
    elseif line:match("%S") then
      log("Skipped, not a time zone: " .. line)
    end
  end

  local shown
  local function tick()
    local now = os.time()
    local text = os.date("%H:%M")
    if now < 1700000000 or text == shown then return end
    shown = text
    time:set { text = text }
    date:set { text = os.date("%A, ") .. os.date("*t").day .. os.date(" %B") }
    week:set { text = "Week " .. os.date("%V") .. ", " .. os.date("%Y") }
    for _, z in ipairs(zones) do
      local summer = z.summer and z.summer(now, z.offset) and 3600 or 0
      z.tile:set { value = os.date("!%H:%M", now + z.offset + summer) }
    end
  end
  tick()
  timer.every(1000, tick)
end

return {
  name = "Clock",
  version = "1.0",
  description = "Large time, date, week number and world clocks",
  settings = {
    { key = "zones", label = "World clocks, one per line: name | hours from UTC in winter | eu or us for summer time",
      type = "lines", default = "London | 0 | eu\nNew York | -5 | us\nTokyo | 9" },
  },
  start = start,
}

-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local function start(cfg)
  local list = {}
  local grid = ui.grid { cols = cfg.columns, row_h = 68 }
  for line in cfg.services:gmatch("[^\r\n]+") do
    local name, url, want = line:match("^%s*(.-)%s*|%s*(https?://[^%s|]+)%s*|?%s*(%d*)%s*$")
    if name then
      list[#list + 1] = { url = url, want = tonumber(want), tile = ui.tile { parent = grid, title = name, value = "..." } }
    elseif line:match("%S") then
      log("Skipped, not a service: " .. line)
    end
  end
  if #list == 0 then
    ui.clear()
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Enter your services in the web GUI" }
    return
  end

  -- One at a time: only eight requests fit in the queue.
  local function check(i)
    if not wifi.connected() then return timer.after(1000, function() check(i) end) end
    local s = list[i]
    if not s then return timer.after(math.max(cfg.interval_s, 5) * 1000, function() check(1) end) end
    http.get(s.url, {}, function(status, body)
      local up, text = status >= 200 and status < 400, status
      if s.want then up = status == s.want end
      if status == 0 then
        -- The firmware drops the status of a page over 24 KB, but the server did answer.
        up = not s.want and body:find("larger than", 1, true) ~= nil
        text = up and "Answers" or body:find("larger than", 1, true) and "Page too big" or "Down"
        if not up then log(s.url .. ": " .. body) end
      end
      s.tile:set { value = text, active = true, color = up and "good" or "bad" }
      check(i + 1)
    end)
  end
  check(1)
end

return {
  name = "Services",
  version = "1.0",
  description = "A green or red tile with the HTTP status of each URL",
  settings = {
    { key = "services", label = "Services, one per line: name | URL | optional expected status (otherwise 200 to 399)",
      type = "lines", default = "" },
    { key = "columns", label = "Columns", type = "number", default = 2 },
    { key = "interval_s", label = "Seconds between rounds", type = "number", default = 60 },
  },
  start = start,
}

-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local history = { sent = 0, lost = 0, sum = 0, min = nil, max = nil }

local function start(cfg)
  local limit = cfg.slow_ms
  local w, h = ui.width, ui.height
  local big = ui.label { x = 12, y = 6, w = w - 130, size = 48, text = "--" }
  ui.label { x = 12, y = 62, w = w - 130, size = 14, color = "muted", text = "ms to " .. cfg.host }
  local loss = ui.label { x = w - 120, y = 14, w = 108, size = 20, align = "right", text = "" }
  ui.label { x = w - 120, y = 40, w = 108, size = 14, align = "right", color = "muted", text = "packet loss" }
  local chart = ui.chart { x = 8, y = 86, w = w - 16, h = h - 120, points = 60, min = 0, max = limit }
  local stats = ui.label { x = 12, y = h - 28, w = w - 24, size = 14, color = "muted", text = "Waiting for the first reply" }

  local busy = false
  local function probe()
    if busy then return end
    busy = true
    ping(cfg.host, function(ms)
      busy = false
      history.sent = history.sent + 1
      if ms then
        history.sum = history.sum + ms
        history.min = math.min(history.min or ms, ms)
        history.max = math.max(history.max or ms, ms)
        big:set { text = tostring(ms), color = ms > limit and "warn" or "good" }
      else
        history.lost = history.lost + 1
        big:set { text = "lost", color = "bad" }
      end
      chart:push(ms)
      loss:set { text = string.format("%.1f%%", 100 * history.lost / history.sent) }
      local got = history.sent - history.lost
      if got > 0 then
        stats:set { text = string.format("min %d   avg %.0f   max %d   sent %d",
          history.min, history.sum / got, history.max, history.sent) }
      end
    end)
  end
  probe()
  timer.every(math.max(cfg.interval_s, 1) * 1000, probe)
end

return {
  name = "Ping",
  version = "1.0",
  description = "Latency, packet loss and history for one host",
  settings = {
    { key = "host", label = "Host", type = "text", default = "1.1.1.1" },
    { key = "interval_s", label = "Seconds between pings", type = "number", default = 2 },
    { key = "slow_ms", label = "Slow above (ms), also the chart height", type = "number", default = 100 },
  },
  start = start,
}

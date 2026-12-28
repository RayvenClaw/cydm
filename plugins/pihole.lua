-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local function start(cfg)
  if cfg.url == "" then
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Enter the Pi-hole URL and password in the web GUI" }
    return
  end
  local base = cfg.url:gsub("/+$", ""):gsub("/admin$", "")
  local minutes = math.max(math.floor(cfg.pause_min), 1)
  local grid = ui.grid { cols = 2, row_h = 68 }
  local function tile(title) return ui.tile { parent = grid, title = title, value = "..." } end
  local total, percent, blocked, clients = tile("Queries, 24 h"), tile("Blocked"), tile("Blocked queries"), tile("Active clients")
  local sid, paused, button, refresh
  local busy, locked = false, false

  local function request(path, body, done, again)
    local opts = { headers = { ["X-FTL-SID"] = sid, ["Content-Type"] = "application/json" }, body = body and json.encode(body) }
    local function answer(status, text)
      if status == 200 then return done(json.decode(text)) end
      busy = false
      if status ~= 401 then return ui.toast("Pi-hole: " .. (status == 0 and text or status)) end
      if again or path == "/api/auth" then
        locked = true  -- repeated wrong logins would lock the user out as well
        return ui.toast("Pi-hole rejected the password. With 2FA on, use an app password.")
      end
      busy = true
      request("/api/auth", { password = cfg.password }, function(d)
        sid = d.session.sid
        request(path, body, done, true)
      end)
    end
    if body then http.post(base .. path, opts, answer) else http.get(base .. path, opts, answer) end
  end

  local function showBlocking(d)
    busy = false
    paused = d.blocking == "disabled"
    local text = "Pause " .. minutes .. " min"
    if paused then
      local left = d.timer and math.floor(d.timer)
      text = (left and string.format("Paused, %d:%02d left.", left // 60, left % 60) or "Paused.") .. " Tap to resume"
    end
    button:set { text = text, color = paused and 0x8A4B00 or "tile" }
  end

  button = ui.button { x = 6, y = ui.height - 52, w = ui.width - 12, h = 46, text = "Connecting", on_click = function()
    if busy or locked or paused == nil then return end
    busy = true
    request("/api/dns/blocking", paused and { blocking = true } or { blocking = false, timer = minutes * 60 }, showBlocking)
  end }

  refresh = function()
    if busy or locked or not wifi.connected() then return end
    busy = true
    request("/api/stats/summary", nil, function(d)
      total:set { value = d.queries.total }
      blocked:set { value = d.queries.blocked }
      percent:set { value = string.format("%.1f %%", d.queries.percent_blocked) }
      clients:set { value = d.clients.active }
      request("/api/dns/blocking", nil, showBlocking)
    end)
  end
  refresh()
  timer.every(math.max(cfg.interval_s, 2) * 1000, refresh)
end

return {
  name = "Pi-hole",
  version = "1.0",
  description = "Queries, share blocked and a pause button (Pi-hole 6 or newer)",
  settings = {
    { key = "url", label = "URL, for example http://192.168.1.2", type = "text", default = "" },
    { key = "password", label = "Password or app password", type = "secret", default = "" },
    { key = "pause_min", label = "Minutes to pause", type = "number", default = 5 },
    { key = "interval_s", label = "Seconds between updates", type = "number", default = 10 },
  },
  start = start,
}

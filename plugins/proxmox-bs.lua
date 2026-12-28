-- Copyright (C) 2026 RayvenClaw
-- SPDX-License-Identifier: GPL-3.0-only
-- The choice of requests follows the Proxmox Backup Server widget of homepage (GPL-3.0),
-- https://github.com/gethomepage/homepage.
local function level(p) return p >= 90 and "bad" or p >= 80 and "warn" or nil end

local function ago(seconds)
  if seconds < 3600 then return seconds // 60 .. " min ago" end
  if seconds < 172800 then return seconds // 3600 .. " h ago" end
  return seconds // 86400 .. " days ago"
end

-- Tasks are flat objects; reading them from the text costs far less memory than decoding the list.
local function tasks(text)
  local list = {}
  for e in text:gmatch("{[^{}]*}") do
    if e:find('"upid"', 1, true) then
      list[#list + 1] = { status = e:match('"status":"([^"]*)'), start = tonumber(e:match('"starttime":(%d+)')) or 0,
        kind = e:match('"worker_type":"([^"]*)') or "task" }
    end
  end
  return list
end

local function start(cfg)
  if cfg.url == "" or cfg.token == "" then
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Enter the Backup Server URL and an API token in the web GUI" }
    return
  end
  local base = cfg.url:gsub("/+$", "") .. "/api2/json"
  local opts = { headers = { Authorization = "PBSAPIToken=" .. cfg.token }, ca = cfg.ca:find("BEGIN CERTIFICATE", 1, true) and cfg.ca or nil }
  local grid = ui.grid { cols = 2, row_h = 68 }
  local function tile(title) return ui.tile { parent = grid, title = title, value = "..." } end
  local last, failed, count, host = tile("Last good backup"), tile("Failed tasks, 24 h"), tile("Backups, 24 h"), tile("Server")
  local stores = {}

  local STEPS = {
    { function() return "/nodes/localhost/tasks?typefilter=backup&limit=40" end, function(text, now)
      local good, recent, list = nil, 0, tasks(text)
      for _, t in ipairs(list) do
        if t.status and (t.status == "OK" or t.status:find("^WARNINGS")) and t.start > (good or 0) then good = t.start end
        if t.start > now - 86400 then recent = recent + 1 end
      end
      local age = good and now - good
      local late = not age or age > cfg.late_h * 3600
      last:set { value = age and ago(math.max(age, 0)) or "None", active = late, color = late and "bad" or "tile" }
      count:set { value = recent == 40 and "40+" or recent }
    end },
    { function(now) return "/nodes/localhost/tasks?errors=1&limit=30&since=" .. now - 86400 end, function(text)
      local n, kind = 0, nil
      for _, t in ipairs(tasks(text)) do
        if t.status and t.status ~= "OK" and not t.status:find("^WARNINGS") then n, kind = n + 1, kind or t.kind end
      end
      failed:set { value = n == 0 and "None" or (n == 30 and "30+" or n) .. ", " .. kind, active = n > 0, color = n > 0 and "bad" or "tile" }
    end },
    { function() return "/nodes/localhost/status" end, function(text)
      local d = json.decode(text).data
      host:set { title = string.format("Server, RAM %.0f %%", 100 * d.memory.used / d.memory.total), value = string.format("CPU %.0f %%", 100 * d.cpu) }
    end },
    { function() return "/status/datastore-usage" end, function(text, now)
      for _, s in ipairs(json.decode(text).data) do
        local t = stores[s.store] or tile(s.store)
        stores[s.store] = t
        local p = s.used and s.total and s.total > 0 and 100 * s.used / s.total
        local full = s["estimated-full-date"]
        local days = full and full > now and (full - now) // 86400
        t:set { title = s.store .. (days and days < 1000 and string.format(", full in %d d", days) or ""),
          value = p and string.format("%.0f %% full", p) or "Unavailable",
          active = not p or level(p) ~= nil, color = not p and "bad" or level(p) or "tile" }
      end
    end },
  }

  local function step(i)
    local now = os.time()
    if not wifi.connected() or now < 1700000000 then return timer.after(1000, function() step(i) end) end
    local s = STEPS[i]
    if not s then return timer.after(math.max(cfg.interval_s, 10) * 1000, function() step(1) end) end
    http.get(base .. s[1](now), opts, function(status, text)
      if status == 200 then
        s[2](text, now)
      elseif status == 403 and i == 3 then
        host:set { value = "No access" }
      else
        ui.toast("Backup Server: " .. (status == 401 and "token rejected" or status ~= 0 and "HTTP " .. status
          or text:find("larger than", 1, true) and text or "no connection, or the certificate is not trusted"))
        if i == 1 then return timer.after(15000, function() step(1) end) end
      end
      step(i + 1)
    end)
  end
  step(1)
end

return {
  name = "Proxmox Backup",
  version = "1.0",
  description = "Last good backup, failed tasks and datastore usage of a Proxmox Backup Server, read only",
  settings = {
    { key = "url", label = "URL, for example https://192.168.1.6:8007", type = "text", default = "" },
    { key = "token", label = "API token with role Audit on /: user@pbs!name:secret", type = "secret", default = "" },
    { key = "ca", label = "Contents of /etc/proxmox-backup/proxy.pem (empty if the server has a public certificate)", type = "lines", default = "" },
    { key = "late_h", label = "Warn when the last good backup is older than (hours)", type = "number", default = 26 },
    { key = "interval_s", label = "Seconds between updates", type = "number", default = 60 },
  },
  start = start,
}

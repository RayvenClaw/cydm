-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local DISK = "{name status temp rotational numErrors fsSize fsFree}"
local function level(v) return v >= 90 and "bad" or v >= 75 and "warn" or "good" end
local function words(s) return (s:lower():gsub("_", " "):gsub("^%l", string.upper)) end

local function size(kb)
  local tb = kb / 1e9 * 1.024
  return tb >= 1 and string.format("%.1f TB", tb) or string.format("%.0f GB", tb * 1000)
end

-- Unraid reports when it was started, in UTC. os.time() reads local time, so the zone's offset is added.
local function uptime(iso)
  local y, mo, d, h, mi = (iso or ""):match("^(%d+)-(%d+)-(%d+)T(%d+):(%d+)")
  local now = os.time()
  if not y or now < 1700000000 then return "n/a" end
  local t = os.time { year = tonumber(y), month = tonumber(mo), day = tonumber(d), hour = tonumber(h), min = tonumber(mi), isdst = false }
  local utc = os.date("!*t", now)
  utc.isdst = false
  local s = math.max(os.time(utc) - t, 0)
  local days, hours = s // 86400, s // 3600 % 24
  return days > 0 and days .. " d " .. hours .. " h" or hours .. " h " .. s // 60 % 60 .. " min"
end

local function start(cfg)
  if cfg.url == "" or cfg.key == "" then
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Enter the Unraid URL and an API key in the web GUI" }
    return
  end
  local url = cfg.url:gsub("/+$", ""):gsub("/graphql$", "") .. "/graphql"
  local headers = { ["x-api-key"] = cfg.key, ["Content-Type"] = "application/json" }
  local ca = cfg.ca:match("%-%-%-%-%-BEGIN CERTIFICATE.*%-%-%-%-%-END CERTIFICATE%-%-%-%-%-")
  local column = ui.width // 3
  local function gauge(i, name)
    local x = (i - 1) * column
    local dial = ui.gauge { x = x + (column - 90) // 2, y = 8, w = 90, h = 90 }
    local label = ui.label { x = x, y = 100, w = column, size = 14, align = "center", color = "muted", text = name }
    return function(v, title)
      if v then dial:set { value = v, color = level(v) } end
      if title then label:set { text = title } end
    end
  end
  local cpu, ram, full = gauge(1, "CPU"), gauge(2, "RAM"), gauge(3, "Array")
  local grid, pools = ui.grid { y = 122, cols = 2, row_h = 68 }, {}
  local function tile(title) return ui.tile { parent = grid, title = title, value = "..." } end
  local function show(t, title, value, color)
    t:set { title = title, value = value, active = color ~= nil, color = color or "tile", hidden = false }
  end
  local array, free, disks, heat = tile("Array"), tile("Array free"), tile("Disks"), tile("Disk temperature")
  local docker, vms, notices, up = tile("Containers"), tile("VMs"), tile("Notifications"), tile("Uptime")

  local function showArray(a)
    local parity = a.parityCheckStatus or {}
    local busy = parity.status == "RUNNING" or parity.status == "PAUSED"
    if busy then
      show(array, "Parity check" .. (parity.status == "PAUSED" and ", paused" or ""), string.format("%.0f %%", parity.progress or 0), "warn")
    else
      show(array, "Array", words(a.state or "unknown"), a.state ~= "STARTED" and "bad" or nil)
    end
    local kb = a.capacity and a.capacity.kilobytes or {}
    local total, left = tonumber(kb.total) or 0, tonumber(kb.free) or 0
    if total > 0 then
      full((tonumber(kb.used) or 0) / total * 100, "Array")  -- dividing first: integers have 32 bits
      show(free, "Free of " .. size(total), size(left))
    else
      free:set { hidden = true }  -- stopped, or a server with pools only
    end

    local count, problems, problem, color, hot, over = 0, 0
    local used, fullest = 0, nil
    for _, list in ipairs { a.parities or {}, a.disks or {}, a.caches or {} } do
      for _, d in ipairs(list) do
        local status, name = d.status or "DISK_OK", d.name or "?"
        if status ~= "DISK_NP" then  -- an empty slot
          count = count + 1
          local errors = tonumber(d.numErrors) or 0
          if status ~= "DISK_OK" or errors > 0 then
            problems = problems + 1
            if status ~= "DISK_OK" and color ~= "bad" then
              problem, color = name .. ": " .. words(status:gsub("^DISK_", "")):gsub("^Dsbl", "Disabled"):gsub("^Np", "Missing"), "bad"
            elseif not problem then
              problem, color = name .. string.format(": %.0f errors", errors), "warn"
            end
          end
          -- Unraid's own defaults: hard disks warn at 45 °C and SSDs at 60, critical is 10 more.
          local above = d.temp and d.temp > 0 and d.temp - (d.rotational == false and 60 or 45)
          if above and (not over or above > over) then hot, over = d, above end
        end
        local fs = tonumber(d.fsSize) or 0
        if list == a.caches and fs > 0 then
          used = used + 1
          local p = 100 - (tonumber(d.fsFree) or 0) / fs * 100
          if not fullest or p > fullest then fullest = p end
          pools[used] = pools[used] or tile("")
          show(pools[used], "Pool " .. name, string.format("%.0f %% full", p), p >= 75 and level(p) or nil)
        end
      end
    end
    if total == 0 and fullest then full(fullest, used > 1 and "Fullest pool" or "Pool") end
    for i = used + 1, #pools do pools[i]:set { hidden = true } end
    show(disks, problems > 0 and string.format("%d of %d disks", problems, count) or "Disks", problem or count .. " OK", color)
    if hot then
      show(heat, "Temperature, " .. (hot.name or "?"), string.format("%.0f °C", hot.temp), over >= 10 and "bad" or over >= 0 and "warn" or nil)
    else
      show(heat, "Disk temperature", "All asleep")
    end
  end

  local function running(t, title, list)
    local n = 0
    for _, e in ipairs(list) do if e.state == "RUNNING" then n = n + 1 end end
    show(t, title, n .. " of " .. #list .. " running")
  end

  -- Separate requests: without Docker, VMs or the permission to see them, only that answer is an error.
  -- None of these fields wakes a sleeping disk.
  local STEPS = {
    { "metrics{cpu{percentTotal}memory{percentTotal}}info{os{uptime}}", function(d)
      cpu(d.metrics.cpu and d.metrics.cpu.percentTotal)
      ram(d.metrics.memory and d.metrics.memory.percentTotal)
      show(up, "Uptime", uptime(d.info and d.info.os and d.info.os.uptime))
    end, "metrics", { up } },
    { "array{state capacity{kilobytes{free used total}}parityCheckStatus{status progress}parities" .. DISK .. "disks" .. DISK .. "caches" .. DISK .. "}",
      function(d) showArray(d.array) end, "array", { array, free, disks, heat } },
    { "docker{containers{state}}", function(d) running(docker, "Containers", d.docker.containers or {}) end, "docker", { docker } },
    { "vms{domains{state}}", function(d) running(vms, "VMs", d.vms.domains or {}) end, "vms", { vms } },
    { "notifications{overview{unread{warning alert total}}}", function(d)
      local n = d.notifications.overview.unread
      show(notices, "Notifications", n.total == 0 and "None" or n.total .. " unread", n.alert > 0 and "bad" or n.warning > 0 and "warn" or nil)
    end, "notifications", { notices } },
  }

  local function step(i)
    if not wifi.connected() then return timer.after(1000, function() step(i) end) end
    local s = STEPS[i]
    if not s then return timer.after(math.max(cfg.interval_s, 5) * 1000, function() step(1) end) end
    http.post(url, { headers = headers, ca = ca, body = json.encode { query = "{" .. s[1] .. "}" } }, function(status, text)
      local ok, d = pcall(json.decode, text)
      d = ok and type(d) == "table" and d or {}
      if status == 200 and d.data and d.data[s[3]] then
        s[2](d.data)
      elseif status == 0 or status >= 500 or i == 1 then
        local e = d.errors and d.errors[1] and d.errors[1].message
        ui.toast("Unraid: " .. (status == 0 and text or status >= 300 and status < 400 and "use the https:// address it redirects to"
          or (status == 401 or status == 403) and "API key rejected" or e or status == 404 and "no API here, needs Unraid 7.2" or "HTTP " .. status))
        return timer.after(15000, function() step(1) end)
      else
        for _, t in ipairs(s[4]) do t:set { hidden = true } end
      end
      step(i + 1)
    end)
  end
  step(1)
end

return {
  name = "Unraid",
  version = "1.0",
  description = "CPU, RAM, array, disks, pools, containers, VMs and notifications of an Unraid server (7.2 or newer), read only",
  settings = {
    { key = "url", label = "URL, for example http://192.168.1.5", type = "text", default = "" },
    { key = "key", label = "API key with the role VIEWER", type = "secret", default = "" },
    { key = "ca", label = "Only for https with a self-signed certificate: that certificate, without its private key", type = "lines", default = "" },
    { key = "interval_s", label = "Seconds between updates", type = "number", default = 10 },
  },
  start = start,
}

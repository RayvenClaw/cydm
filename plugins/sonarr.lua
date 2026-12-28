-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
-- sonarr.lua and radarr.lua are the same except for this table: change both.
local APP = {
  name = "Sonarr", port = 8989, days = 7,
  description = "Downloads, missing episodes, health and what airs in the next days",
}

-- Epoch of a calendar entry. os.time() reads local time, so UTC entries need the zone's offset added.
local function when(event)
  local y, mo, d, rest = event:match("\nDTSTART[^:\n]*:(%d%d%d%d)(%d%d)(%d%d)([^\r\n]*)")
  if not y then return end
  local h, mi = rest:match("^T(%d%d)(%d%d)")
  local t = os.time { year = tonumber(y), month = tonumber(mo), day = tonumber(d), hour = tonumber(h or 0), min = tonumber(mi or 0),
    isdst = rest:sub(-1) ~= "Z" and os.date("*t").isdst or false }
  if rest:sub(-1) == "Z" then
    local now = os.time()
    t = t + now - os.time(os.date("!*t", now))
  end
  return t, h ~= nil
end

-- The calendar feed is several times smaller than the calendar API.
local function upcoming(text)
  local list, today = {}, os.date("*t")
  local midnight = os.time { year = today.year, month = today.month, day = today.day, hour = 0 }
  for event in text:gmatch("BEGIN:VEVENT(.-)END:VEVENT") do
    local t, timed = when(event)
    local name = event:gsub("\r?\n[ \t]", ""):match("\nSUMMARY[^:\n]*:([^\r\n]*)")
    if t and name and t >= midnight - 3600 and t < midnight + (APP.days + 1) * 86400 then
      list[#list + 1] = { at = t, title = os.date(timed and "%a %d %b, %H:%M" or "%a %d %b", t), value = name:gsub("\\(.)", "%1") }
    end
  end
  table.sort(list, function(a, b) return a.at < b.at end)
  return list
end

local function downloads(records)
  local list, seen = {}, {}
  for _, r in ipairs(records) do
    -- A season pack is listed once per episode.
    if not (r.downloadId and seen[r.downloadId]) then
      seen[r.downloadId or ""] = true
      local state = r.trackedDownloadState
      local text = state and state:find("^import") and "Importing" or (r.status or "unknown"):gsub("^%l", string.upper)
      if (r.size or 0) > 0 then text = text .. string.format(", %.0f %%", 100 * (1 - (r.sizeleft or 0) / r.size)) end
      if r.timeleft and r.status == "downloading" then text = text .. ", " .. r.timeleft .. " left" end
      local trouble = r.trackedDownloadStatus and r.trackedDownloadStatus ~= "ok"
      list[#list + 1] = { title = text, value = r.title or "Unknown", color = trouble and "warn" or nil }
    end
  end
  return list
end

local function start(cfg)
  if cfg.url == "" or cfg.key == "" then
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Enter the " .. APP.name .. " URL and API key in the web GUI" }
    return
  end
  local base = cfg.url:gsub("/+$", "")
  local opts = { headers = { ["X-Api-Key"] = cfg.key } }
  local top = ui.grid { cols = 3, row_h = 62 }
  local function tile(title) return ui.tile { parent = top, title = title, value = "..." } end
  local queue, missing, health = tile("Queue"), tile("Missing"), tile("Health")
  local grid, rows = ui.grid { y = 74, cols = 1, row_h = 62 }, {}

  local function show(items)
    if #items == 0 then items[1] = { title = "Next " .. APP.days .. " days", value = "Nothing planned" } end
    for i = 1, math.max(math.min(#items, 15), #rows) do
      local it = items[i]
      if not rows[i] then rows[i] = ui.tile { parent = grid, title = "", value = "" } end
      if it then
        rows[i]:set { title = it.title, value = it.value, active = it.color ~= nil, color = it.color or "tile", hidden = false }
      else
        rows[i]:set { hidden = true }
      end
    end
  end

  local STEPS = {
    { "/api/v3/queue?pageSize=5", function(text, items)
      local d = json.decode(text)
      queue:set { value = d.totalRecords }
      for _, it in ipairs(downloads(d.records)) do items[#items + 1] = it end
    end },
    { "/api/v3/wanted/missing?pageSize=1&monitored=true", function(text)
      missing:set { value = text:match('"totalRecords":%s*(%d+)') or "?" }
    end },
    { "/api/v3/health", function(text, items)
      local list = json.decode(text)
      health:set { value = #list == 0 and "OK" or #list, active = #list > 0, color = #list > 0 and "warn" or "tile" }
      for _, h in ipairs(list) do items[#items + 1] = { title = "Health", value = h.message or h.source, color = "warn" } end
    end },
    { "/feed/v3/calendar/" .. APP.name .. ".ics?pastDays=1&futureDays=" .. APP.days, function(text, items)
      for _, it in ipairs(upcoming(text)) do items[#items + 1] = it end
    end },
  }

  local function step(i, items)
    if not wifi.connected() or os.time() < 1700000000 then return timer.after(1000, function() step(i, items) end) end
    local s = STEPS[i]
    if not s then
      show(items)
      return timer.after(math.max(cfg.interval_s, 5) * 1000, function() step(1, {}) end)
    end
    http.get(base .. s[1], opts, function(status, text)
      if status == 200 then
        s[2](text, items)
      elseif status ~= 204 then
        ui.toast(APP.name .. ": " .. (status == 401 and "API key rejected" or status == 0 and text or "HTTP " .. status))
        if i == 1 then return timer.after(15000, function() step(1, {}) end) end
      end
      step(i + 1, items)
    end)
  end
  step(1, {})
end

return {
  name = APP.name,
  version = "1.0",
  description = APP.description,
  settings = {
    { key = "url", label = "URL, for example http://192.168.1.10:" .. APP.port, type = "text", default = "" },
    { key = "key", label = "API key (Settings, General)", type = "secret", default = "" },
    { key = "interval_s", label = "Seconds between updates", type = "number", default = 30 },
  },
  start = start,
}

-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local DAYS = 30

-- What predatarr's dashboard says about each problem. "%s" is the instance, indexer or provider concerned.
local PROBLEMS = {
  instance_paused = "%s is paused", instance_sync_failed = "%s could not sync", library_held = "%s: last sync looked wrong",
  arr_health_gate = "%s cannot search now", indexer_failing = "%s is failing", indexer_disabled = "%s refused the login",
  indexer_limited = "%s has no searches left", usenet_provider_paused = "%s is paused", account_expiring = "%s: account ends soon",
  download_client_held = "%s waits for its client", disk_low = "Disk space is low", integrity_failed = "Database is damaged",
  backup_failed = "Last snapshot failed", certificate_expiring = "Certificate ends soon", unclean_stop = "Restarted after a crash",
}

-- Share of the files that meet their target, counted as predatarr does: what it cannot judge is left out.
local function share(ok, below, missing)
  local all = ok + below + missing
  return all > 0 and 100 * ok / all or nil
end

local function percent(v, format) return v and string.format(format or "%.0f %%", v) or "n/a" end

-- Known shares of the last days, oldest first. Only the total is read, the answer also has a line for every target.
local function history(text)
  local list = {}
  local points = text:match('"total":{.-"points":(%b[])') or ""
  for ok, below, missing in points:gmatch('"ok":(%d+),"violation":(%d+),"missing":(%d+)') do
    list[#list + 1] = share(tonumber(ok), tonumber(below), tonumber(missing))
  end
  return list
end

local function start(cfg)
  if cfg.url == "" or cfg.key == "" then
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Enter the predatarr URL and an API key in the web GUI" }
    return
  end
  local base = cfg.url:gsub("/+$", "") .. "/api/v1/"
  local opts = { headers = { ["X-Api-Key"] = cfg.key }, ca = cfg.ca:find("BEGIN CERTIFICATE", 1, true) and cfg.ca or nil }
  local top = ui.grid { cols = 3, row_h = 62 }
  local function tile(title) return ui.tile { parent = top, title = title, value = "..." } end
  local target, open, approve = tile("On target"), tile("To fix"), tile("To approve")
  local chart, floor
  local caption = ui.label { x = 12, y = 132, w = ui.width - 24, size = 14, color = "muted", text = "Loading" }
  local grid, rows = ui.grid { y = 150, cols = 1, row_h = 62 }, {}

  local function draw(list)
    if #list == 0 then return caption:set { text = "No history yet" } end
    local low = math.min(table.unpack(list))
    -- A chart's range is fixed when it is created, so a new low needs a new chart.
    if not chart or low < floor then
      if chart then chart:set { hidden = true } end
      floor = math.max(0, math.floor(low / 10) * 10)
      chart = ui.chart { x = 8, y = 74, w = ui.width - 16, h = 54, points = DAYS, min = floor * 10, max = 1000 }
    end
    -- Charts only take whole numbers: tenths of a percent keep the curve smooth.
    for i = 1, DAYS do
      local v = list[#list - DAYS + i]
      chart:push(v and v * 10)
    end
    caption:set { text = string.format("On target, last %d days: %s to %s", DAYS, percent(list[1], "%.1f %%"), percent(list[#list], "%.1f %%")) }
  end

  local function show(items)
    for i = 1, math.max(#items, #rows) do
      local it = items[i]
      if it and not rows[i] then rows[i] = ui.tile { parent = grid, title = "", value = "" } end
      if it then
        rows[i]:set { title = it[1], value = it[2], active = it[3] ~= nil, color = it[3] or "tile", hidden = false }
      else
        rows[i]:set { hidden = true }
      end
    end
  end

  local STEPS = {
    { "stats", function(text, page)
      local ok, below, missing = 0, 0, 0
      for _, s in ipairs(json.decode(text)) do
        local n = s.statuses
        local o, b, m = n.ok or 0, n.violation or 0, n.missing or 0
        -- Each instance takes 3.5 KB, so the list of all of them could exceed the 24 KB an answer may have.
        page.steps[#page.steps + 1] = { "instances/" .. s.instance_id, function(answer)
          local it, p = json.decode(answer), share(o, b, m)
          page.items[#page.items + 1] = { string.format("%s, %d of %d searches in 24 h", it.name, it.hunt.units_last_day, it.hunt.daily_cap),
            p and string.format("%s, %d to fix", percent(p), b + m) or "Nothing to judge yet" }
        end }
        ok, below, missing = ok + o, below + b, missing + m
      end
      target:set { value = percent(share(ok, below, missing)) }
      open:set { value = below + missing }
    end },
    { "queue/pending", function(text)
      local n = json.decode(text).proposed
      approve:set { value = n, active = n > 0, color = n > 0 and "accent" or "tile" }
    end },
    { "stats/compliance?days=" .. DAYS, function(text) draw(history(text)) end },
    { "system/problems", function(text, page)
      for i, p in ipairs(json.decode(text)) do
        -- ponytail: 10 problems, each tile costs display memory; the rest are on predatarr's dashboard.
        if i > 10 then break end
        local error = p.severity == "error"
        page.items[i] = { error and "Error" or "Warning", ((PROBLEMS[p.kind] or p.kind:gsub("_", " ")):gsub("%%s", function() return p.subject or "Something" end)),
          error and "bad" or "warn" }
      end
    end },
  }

  local function step(i, page)
    if not wifi.connected() then return timer.after(1000, function() step(i, page) end) end
    local s = STEPS[i] or page.steps[i - #STEPS]
    if not s then
      show(page.items)
      return timer.after(math.max(cfg.interval_s, 10) * 1000, function() step(1, { steps = {}, items = {} }) end)
    end
    http.get(base .. s[1], opts, function(status, text)
      if status == 200 then
        s[2](text, page)
      else
        ui.toast("predatarr: " .. (status == 401 and "API key rejected" or status ~= 0 and "HTTP " .. status
          or text:find("larger than", 1, true) and text or "no connection, or the certificate is not trusted"))
        if i == 1 then return timer.after(15000, function() step(1, { steps = {}, items = {} }) end) end
      end
      step(i + 1, page)
    end)
  end
  step(1, { steps = {}, items = {} })
end

return {
  name = "Predatarr",
  version = "1.0",
  description = "Share of files on target with its history, findings, proposals, problems and searches of each Radarr and Sonarr",
  settings = {
    { key = "url", label = "URL, for example https://192.168.1.10:9797", type = "text", default = "" },
    { key = "key", label = "API key, read-only is enough (Settings, Users and keys)", type = "secret", default = "" },
    { key = "ca", label = "Contents of predatarr's ca.pem (empty if the server has a public certificate)", type = "lines", default = "" },
    { key = "interval_s", label = "Seconds between updates", type = "number", default = 60 },
  },
  start = start,
}

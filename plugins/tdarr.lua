-- Copyright (C) 2026 RayvenClaw
-- SPDX-License-Identifier: GPL-3.0-only
-- The statistics query and the way its tables are counted follow the Tdarr widget of homepage (GPL-3.0),
-- https://github.com/gethomepage/homepage. The worker list follows the Tdarr integration of Homarr,
-- https://github.com/homarr-labs/homarr, Copyright (c) 2024 Meier Lukas, Thomas Camlong and Homarr Labs (Apache-2.0).
local function start(cfg)
  if cfg.url == "" then
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Enter the Tdarr URL in the web GUI" }
    return
  end
  local base = cfg.url:gsub("/+$", "") .. "/api/v2/"
  local headers = { ["Content-Type"] = "application/json", ["x-api-key"] = cfg.key ~= "" and cfg.key or nil }
  local query = json.encode { data = { collection = "StatisticsJSONDB", mode = "getById", docID = "statistics" } }
  local top = ui.grid { cols = 3, row_h = 62 }
  local function tile(title) return ui.tile { parent = top, title = title, value = "..." } end
  local queue, errors, saved = tile("Queue"), tile("Errors"), tile("Saved")
  local list, rows = ui.grid { y = 74, cols = 1, row_h = 62 }, {}

  local function statistics(text)
    -- Tables 1 to 3 are transcodes waiting, done and failed; 4 to 6 the same for health checks.
    local function count(n)
      return tonumber(text:match('"table' .. n .. 'ViewableCount":%s*"?(%d+)') or text:match('"table' .. n .. 'Count":%s*"?(%d+)')) or 0
    end
    local bad, gb = count(3) + count(6), tonumber(text:match('"sizeDiff":%s*"?(-?[%d.]+)')) or 0
    queue:set { value = count(1) + count(4) }
    errors:set { value = bad, active = bad > 0, color = bad > 0 and "bad" or "tile" }
    saved:set { value = math.abs(gb) >= 1000 and string.format("%.1f TB", gb / 1000) or string.format("%.0f GB", gb) }
  end

  local function workers(text)
    local items = {}
    -- A server with many busy nodes can exceed the memory limit; the counters above still work then.
    local ok, nodes = pcall(json.decode, text)
    for _, node in pairs(ok and nodes or {}) do
      for _, w in pairs(type(node) == "table" and node.workers or {}) do
        if w.file and w.file ~= "" then
          local eta = w.ETA and w.ETA ~= "" and ", " .. w.ETA .. " left" or ""
          items[#items + 1] = { title = string.format("%s, %.0f %%, %.0f fps%s", node.nodeName or "Node",
            tonumber(w.percentage) or 0, tonumber(w.fps) or 0, eta), value = w.file:match("[^/\\]+$") or w.file }
        end
      end
    end
    table.sort(items, function(a, b) return a.value < b.value end)
    if #items == 0 then items[1] = { title = "Workers", value = ok and "Idle" or "Too much data to show" } end
    for i = 1, math.max(#items, #rows) do
      if not rows[i] then rows[i] = ui.tile { parent = list, title = "", value = "" } end
      rows[i]:set { hidden = items[i] == nil }
      if items[i] then rows[i]:set(items[i]) end
    end
  end

  local function refresh()
    if not wifi.connected() then return timer.after(1000, refresh) end
    http.post(base .. "cruddb", { headers = headers, body = query }, function(status, text)
      if status ~= 200 then
        ui.toast("Tdarr: " .. ((status == 401 or status == 403) and "API key rejected" or status == 0 and text or "HTTP " .. status))
        return timer.after(15000, refresh)
      end
      statistics(text)
      http.get(base .. "get-nodes", { headers = headers }, function(code, body)
        timer.after(math.max(cfg.interval_s, 3) * 1000, refresh)
        if code ~= 200 then return ui.toast("Tdarr nodes: " .. (code == 0 and body or "HTTP " .. code)) end
        workers(body)
      end)
    end)
  end
  refresh()
end

return {
  name = "Tdarr",
  version = "1.0",
  description = "Queue, errors, space saved and what each worker is doing",
  settings = {
    { key = "url", label = "URL, for example http://192.168.1.10:8265", type = "text", default = "" },
    { key = "key", label = "API key, if authentication is on", type = "secret", default = "" },
    { key = "interval_s", label = "Seconds between updates", type = "number", default = 10 },
  },
  start = start,
}

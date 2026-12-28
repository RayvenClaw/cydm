-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
-- Entries are flat objects. Reading fields straight from the text keeps a large cluster within the memory limit.
local function entries(text) return text:gmatch("[%[,]%s*({[^{}]*})") end
local function get(entry, key) return entry:match('"' .. key .. '":"?([^",}]*)') end
local function number(entry, key) return tonumber(get(entry, key)) or 0 end
local function percent(used, total) return total > 0 and 100 * used / total or 0 end
local function level(p) return p >= 90 and "bad" or p >= 80 and "warn" or nil end

local function size(bytes)
  local gb = bytes / 1073741824
  return gb >= 1 and string.format("%.1f GB", gb) or string.format("%.0f MB", gb * 1024)
end

local READ = {
  node = function(e, out)
    local ram = percent(number(e, "mem"), number(e, "maxmem"))
    if get(e, "status") == "online" then
      out[#out + 1] = { string.format("%s, RAM %.0f %%", get(e, "node"), ram), string.format("CPU %.0f %%", 100 * number(e, "cpu")), level(ram) }
    else
      out[#out + 1] = { get(e, "node") or "Node", "Offline", "bad" }
    end
  end,
  storage = function(e, out, seen)
    local name, shared = get(e, "storage"), number(e, "shared") == 1
    if not name or shared and seen[name] then return end
    seen[name] = true
    local p = percent(number(e, "disk"), number(e, "maxdisk"))
    local ok = get(e, "status") == "available"
    out[#out + 1] = { shared and name or name .. " on " .. (get(e, "node") or "?"),
      ok and string.format("%.0f %% full", p) or "Unavailable", not ok and "bad" or level(p) }
  end,
  vm = function(e, out)
    if number(e, "template") == 1 then return end
    local id, status = number(e, "vmid"), get(e, "status") or "unknown"
    out[#out + 1] = { id .. " " .. (get(e, "name") or ""), status == "running"
      and string.format("%.0f %%, %s", 100 * number(e, "cpu"), size(number(e, "mem"))) or status:gsub("^%l", string.upper), nil, id }
  end,
}

local function start(cfg)
  if cfg.url == "" or cfg.token == "" then
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Enter the Proxmox URL and an API token in the web GUI" }
    return
  end
  local base = cfg.url:gsub("/+$", "") .. "/api2/json/cluster/resources?type="
  local opts = { headers = { Authorization = "PVEAPIToken=" .. cfg.token }, ca = cfg.ca:find("BEGIN CERTIFICATE", 1, true) and cfg.ca or nil }
  local grid, tiles = ui.grid { cols = 2, row_h = 68 }, {}
  tiles[1] = ui.tile { parent = grid, title = "Proxmox VE", value = "Connecting" }

  local function show(items)
    if #items == 0 then items[1] = { "Token has no access", "No data" } end
    for i = 1, math.max(#items, #tiles) do
      local it = items[i]
      if it and not tiles[i] then tiles[i] = ui.tile { parent = grid, title = "", value = "" } end
      if it then
        tiles[i]:set { title = it[1], value = it[2], active = it[3] ~= nil, color = it[3] or "tile", hidden = false }
      else
        tiles[i]:set { hidden = true }
      end
    end
  end

  local kinds = { "node" }
  if cfg.storage then kinds[#kinds + 1] = "storage" end
  if cfg.guests then kinds[#kinds + 1] = "vm" end

  local function load(i, items)
    if not wifi.connected() then return timer.after(1000, function() load(i, items) end) end
    local kind = kinds[i]
    if not kind then
      show(items)
      return timer.after(math.max(cfg.interval_s, 5) * 1000, function() load(1, {}) end)
    end
    http.get(base .. kind, opts, function(status, text)
      if status ~= 200 then
        ui.toast("Proxmox: " .. (status == 401 and "token rejected" or status ~= 0 and "HTTP " .. status
          or text:find("larger than", 1, true) and text or "no connection, or the certificate is not trusted"))
        return timer.after(15000, function() load(1, {}) end)
      end
      local found, seen = {}, {}
      for e in entries(text) do READ[kind](e, found, seen) end
      if kind == "vm" then table.sort(found, function(a, b) return a[4] < b[4] end) end
      -- ponytail: 40 tiles, each costs display memory; page through them if someone runs more.
      for _, it in ipairs(found) do if #items < 40 then items[#items + 1] = it end end
      load(i + 1, items)
    end)
  end
  load(1, {})
end

return {
  name = "Proxmox VE",
  version = "1.0",
  description = "Nodes, storage and guests of a Proxmox VE server or cluster, read only",
  settings = {
    { key = "url", label = "URL, for example https://192.168.1.5:8006", type = "text", default = "" },
    { key = "token", label = "API token with role PVEAuditor on /: user@pam!name=secret", type = "secret", default = "" },
    { key = "ca", label = "Contents of /etc/pve/pve-root-ca.pem (empty if the server has a public certificate)", type = "lines", default = "" },
    { key = "storage", label = "Show storage", type = "bool", default = true },
    { key = "guests", label = "Show VMs and containers", type = "bool", default = true },
    { key = "interval_s", label = "Seconds between updates", type = "number", default = 10 },
  },
  start = start,
}

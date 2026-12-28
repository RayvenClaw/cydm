-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local TOGGLE = { light = true, switch = true, fan = true, input_boolean = true }
local RUN = { scene = true, script = true }

local function parse(lines)
  local list = {}
  for line in lines:gmatch("[^\r\n]+") do
    local id, label = line:match("^%s*([a-z0-9_]+%.[a-z0-9_]+)%s*|?%s*(.-)%s*$")
    if id then
      list[#list + 1] = { id = id, domain = id:match("^[^.]+"), label = label ~= "" and label or nil }
    elseif line:match("%S") then
      log("Skipped, not an entity ID: " .. line)
    end
  end
  return list
end

-- One templated request for all entities: /api/states would not fit in RAM.
local function template(list)
  local ids = {}
  for i, e in ipairs(list) do ids[i] = "'" .. e.id .. "'" end
  return "{% set ns = namespace(r=[]) %}{% for e in [" .. table.concat(ids, ",") .. "] %}"
    .. "{% set ns.r = ns.r + [{'s': states(e), 'v': states(e, rounded=True, with_unit=True),"
    .. " 'n': state_attr(e, 'friendly_name') or e}] %}{% endfor %}{{ ns.r | to_json }}"
end

local function explain(status, err)
  if status == 401 then return "Token rejected.\nIt must belong to an admin user." end
  if status == 0 then return "Cannot reach Home Assistant.\n" .. err end
  return "Home Assistant answered " .. status
end

local function start(cfg)
  local list = parse(cfg.entities)
  if cfg.url == "" or cfg.token == "" or #list == 0 then
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Not set up yet" }
    ui.label { x = 12, y = 52, w = ui.width - 24, size = 14, color = "muted",
      text = "Open CYD-M in a browser and fill in the Home Assistant settings: URL, token and entities." }
    return
  end

  local base = cfg.url:gsub("/+$", "")
  local headers = { Authorization = "Bearer " .. cfg.token, ["Content-Type"] = "application/json" }
  local body = json.encode { template = template(list) }
  local grid = ui.grid { cols = cfg.columns, row_h = 68 }
  local busy, refresh = false, nil

  for _, e in ipairs(list) do
    local on_click
    if TOGGLE[e.domain] or RUN[e.domain] then
      on_click = function()
        local service = TOGGLE[e.domain] and "toggle" or "turn_on"
        http.post(base .. "/api/services/homeassistant/" .. service,
          { headers = headers, body = json.encode { entity_id = e.id } },
          function(status, err)
            if status ~= 200 then ui.toast(explain(status, err)) end
            refresh()
          end)
      end
    end
    e.tile = ui.tile { parent = grid, title = e.label or e.id, value = "...", on_click = on_click }
  end

  refresh = function()
    if busy then return end
    busy = true
    http.post(base .. "/api/template", { headers = headers, body = body }, function(status, text)
      busy = false
      if status ~= 200 then return ui.toast(explain(status, text)) end
      local states = json.decode(text)
      for i, e in ipairs(list) do
        local st = states[i]
        local value = st.v
        if RUN[e.domain] then value = "Run" end
        e.tile:set { title = e.label or st.n, value = value, active = st.s == "on" }
      end
    end)
  end
  refresh()
  timer.every(math.max(cfg.interval_s, 2) * 1000, refresh)
end

return {
  name = "Home Assistant",
  version = "1.0",
  description = "Live tiles for your entities; tap lights, switches, fans, scenes and scripts",
  settings = {
    { key = "url", label = "URL, for example http://192.168.1.10:8123", type = "text", default = "" },
    { key = "token", label = "Long-lived access token (admin user)", type = "secret", default = "" },
    { key = "entities", label = "Entities, one per line: entity_id | optional label", type = "lines", default = "" },
    { key = "columns", label = "Columns", type = "number", default = 2 },
    { key = "interval_s", label = "Seconds between updates", type = "number", default = 5 },
  },
  start = start,
}

-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local BANDS = { { 20, "Good", "good" }, { 40, "Fair", "good" }, { 60, "Moderate", "accent" }, { 80, "Poor", "warn" },
  { 100, "Very poor", "bad" }, { math.huge, "Extremely poor", "bad" } }
local POLLEN = { "alder", "birch", "grass", "mugwort", "olive", "ragweed" }

local function show(v, format) return v and string.format(format or "%.0f", v) or "n/a" end

local function start(cfg)
  local w = ui.width
  local lat, lon = cfg.location:match("^%s*(-?[%d.]+)[,%s]+(-?[%d.]+)%s*$")
  if not lat then
    ui.label { x = 12, y = 20, w = w - 24, size = 20, text = "Enter a location in the web GUI, for example 48.21, 16.37" }
    return
  end
  local big = ui.label { x = 12, y = 6, size = 48, text = "--" }
  local band = ui.label { x = 120, y = 10, w = w - 132, size = 20, align = "right", text = "Loading" }
  ui.label { x = 120, y = 38, w = w - 132, size = 14, align = "right", color = "muted", text = "European AQI" }
  local grid = ui.grid { y = 60, cols = 3, row_h = 60 }
  local function tile(title) return ui.tile { parent = grid, title = title, value = "..." } end
  local pm25, pm10, ozone = tile("PM2.5"), tile("PM10"), tile("Ozone")
  local no2, uv, pollen = tile("NO2"), tile("UV index"), tile("Pollen")

  local url = "https://air-quality-api.open-meteo.com/v1/air-quality?latitude=" .. lat .. "&longitude=" .. lon
    .. "&current=european_aqi,pm2_5,pm10,ozone,nitrogen_dioxide,uv_index,"
    .. table.concat(POLLEN, "_pollen,") .. "_pollen&timezone=auto"

  local function draw(c)
    local aqi = c.european_aqi
    for _, b in ipairs(BANDS) do
      if aqi and aqi <= b[1] then
        band:set { text = b[2], color = b[3] }
        break
      end
    end
    if not aqi then band:set { text = "No data", color = "muted" } end
    big:set { text = show(aqi) }
    pm25:set { value = show(c.pm2_5, "%.1f") }
    pm10:set { value = show(c.pm10) }
    ozone:set { value = show(c.ozone) }
    no2:set { value = show(c.nitrogen_dioxide) }
    uv:set { value = show(c.uv_index, "%.1f") }
    -- Open-Meteo only has pollen for Europe, and only in season.
    local most, name
    for _, p in ipairs(POLLEN) do
      local v = c[p .. "_pollen"]
      if v and v > (most or -1) then most, name = v, p end
    end
    pollen:set { title = (most or 0) > 0 and name:gsub("^%l", string.upper) or "Pollen", value = show(most) }
  end

  local function refresh()
    if not wifi.connected() then return timer.after(1000, refresh) end
    http.get(url, {}, function(status, body)
      timer.after(status == 200 and 30 * 60000 or 60000, refresh)
      if status ~= 200 then return ui.toast("Open-Meteo: " .. (status == 0 and body or status)) end
      draw(json.decode(body).current)
    end)
  end
  refresh()
end

return {
  name = "Air quality",
  version = "1.0",
  description = "European AQI, PM2.5, PM10, ozone, NO2 (µg/m³), UV and the strongest pollen (grains/m³). Data: Open-Meteo.com (CC BY 4.0) and CAMS",
  settings = { { key = "location", label = "Latitude, longitude", type = "text", default = "" } },
  start = start,
}

-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local CODES = {
  [0] = "Clear", [1] = "Mostly clear", [2] = "Partly cloudy", [3] = "Overcast", [45] = "Fog", [48] = "Freezing fog",
  [51] = "Light drizzle", [53] = "Drizzle", [55] = "Heavy drizzle", [56] = "Freezing drizzle", [57] = "Freezing drizzle",
  [61] = "Light rain", [63] = "Rain", [65] = "Heavy rain", [66] = "Freezing rain", [67] = "Freezing rain",
  [71] = "Light snow", [73] = "Snow", [75] = "Heavy snow", [77] = "Snow grains",
  [80] = "Light showers", [81] = "Showers", [82] = "Heavy showers", [85] = "Snow showers", [86] = "Snow showers",
  [95] = "Thunderstorm", [96] = "Thunder and hail", [99] = "Thunder and hail",
}

local function draw(d)
  local w, h = ui.width, ui.height
  local now, temps, rain = d.current, d.hourly.temperature_2m, d.hourly.precipitation_probability
  local lo, hi, wet, wet_at = math.huge, -math.huge, 0, nil
  for i, time in ipairs(d.hourly.time) do
    local t, r = temps[i], rain[i] or 0
    if t then lo, hi = math.min(lo, t), math.max(hi, t) end
    if r > wet then wet, wet_at = r, time:sub(-5) end
  end
  if lo > hi then lo, hi = 0, 0 end

  -- A chart's range is fixed when it is created, so every update draws the page again.
  ui.clear()
  ui.label { x = 12, y = 6, size = 48, text = string.format("%.0f°", now.temperature_2m) }
  ui.label { x = 130, y = 10, w = w - 142, size = 20, align = "right", text = CODES[now.weather_code] or "" }
  ui.label { x = 130, y = 38, w = w - 142, size = 14, align = "right", color = "muted",
    text = string.format("feels like %.0f°", now.apparent_temperature) }
  ui.label { x = 12, y = 64, w = w - 24, size = 14, color = "muted",
    text = string.format("Humidity %.0f %%   Wind %.0f km/h", now.relative_humidity_2m, now.wind_speed_10m) }
  -- Charts only take whole numbers: tenths keep the curve smooth.
  local chart = ui.chart { x = 8, y = 86, w = w - 16, h = h - 142, points = #d.hourly.time,
    min = math.floor(lo * 10) - 10, max = math.ceil(hi * 10) + 10 }
  for i in ipairs(d.hourly.time) do chart:push(temps[i] and temps[i] * 10) end
  ui.label { x = 12, y = h - 50, w = w - 24, size = 14, color = "muted",
    text = string.format("Next 24 h: %.0f° to %.0f°", lo, hi) }
  ui.label { x = 12, y = h - 30, w = w - 24, size = 20,
    text = wet_at and string.format("Rain %d %% at %s", wet, wet_at) or "No rain expected" }
end

local function start(cfg)
  local lat, lon = cfg.location:match("^%s*(-?[%d.]+)[,%s]+(-?[%d.]+)%s*$")
  local info = ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Loading" }
  if not lat then return info:set { text = "Enter a location in the web GUI, for example 48.21, 16.37" } end
  local url = "https://api.open-meteo.com/v1/forecast?latitude=" .. lat .. "&longitude=" .. lon
    .. "&current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m"
    .. "&hourly=temperature_2m,precipitation_probability&forecast_hours=24&timezone=auto"

  local function refresh()
    if not wifi.connected() then return timer.after(1000, refresh) end
    http.get(url, {}, function(status, body)
      timer.after(status == 200 and 15 * 60000 or 60000, refresh)
      if status ~= 200 then return ui.toast("Open-Meteo: " .. (status == 0 and body or status)) end
      draw(json.decode(body))
    end)
  end
  refresh()
end

return {
  name = "Weather",
  version = "1.0",
  description = "Current conditions, temperature curve and rain chance for the next 24 hours. Data: Open-Meteo.com (CC BY 4.0)",
  settings = { { key = "location", label = "Latitude, longitude", type = "text", default = "" } },
  start = start,
}

-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local function start(cfg)
  local grid = ui.grid { cols = cfg.columns, row_h = 68 }
  local count = 0
  for line in cfg.actions:gmatch("[^\r\n]+") do
    local name, url, body = line:match("^%s*(.-)%s*|%s*(https?://[^%s|]+)%s*|?%s*(.-)%s*$")
    if name then
      count = count + 1
      local busy, tile = false, nil
      tile = ui.tile { parent = grid, title = "Tap to run", value = name, on_click = function()
        if busy then return end
        busy = true
        tile:set { title = "Running", active = true }
        local opts = body ~= "" and { headers = { ["Content-Type"] = "application/json" }, body = body } or {}
        http.post(url, opts, function(status, text)
          busy = false
          local ok = status >= 200 and status < 300
          tile:set { title = ok and "Done" or "Failed", active = false }
          if not ok then ui.toast(name .. ": " .. (status == 0 and text or "HTTP " .. status)) end
          timer.after(3000, function() if not busy then tile:set { title = "Tap to run" } end end)
        end)
      end }
    elseif line:match("%S") then
      log("Skipped, not an action: " .. line)
    end
  end
  if count == 0 then
    ui.clear()
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Enter your webhooks in the web GUI" }
  end
end

return {
  name = "Wake & run",
  version = "1.0",
  description = "Buttons that POST to webhooks: n8n, Node-RED, Home Assistant, your own scripts",
  settings = {
    { key = "actions", label = "Buttons, one per line: name | URL | optional JSON body", type = "lines", default = "" },
    { key = "columns", label = "Columns", type = "number", default = 2 },
  },
  start = start,
}

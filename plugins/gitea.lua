-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local STATES = {
  success = { "Passed", "good" }, warning = { "Warnings", "warn" }, skipped = { "Skipped" },
  failure = { "Failed", "bad" }, error = { "Failed", "bad" }, pending = { "Running", "accent" },
}

local function start(cfg)
  local list = {}
  local grid = ui.grid { cols = 1, row_h = 62 }
  for line in cfg.repos:gmatch("[^\r\n]+") do
    local name = line:match("^%s*([%w._-]+/[%w._-]+)%s*$")
    if name then
      list[#list + 1] = { name = name, tile = ui.tile { parent = grid, title = name, value = "..." } }
    elseif line:match("%S") then
      log("Skipped, not owner/repo: " .. line)
    end
  end
  if #list == 0 or cfg.url == "" then
    ui.clear()
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Enter the server, a token and your repositories in the web GUI" }
    return
  end
  local base = cfg.url:gsub("/+$", "") .. "/api/v1/repos/"
  local opts = { headers = { Accept = "application/json", Authorization = cfg.token ~= "" and "token " .. cfg.token or nil } }

  local function check(i)
    if not wifi.connected() then return timer.after(1000, function() check(i) end) end
    local r = list[i]
    if not r then return timer.after(math.max(cfg.interval_s, 10) * 1000, function() check(1) end) end
    http.get(base .. r.name, opts, function(status, text)
      if status ~= 200 then
        r.tile:set { value = status == 401 and "Token rejected" or status == 403 and "Token lacks access"
          or status == 404 and "Not found" or status == 0 and "No connection" or "HTTP " .. status, active = false, color = "tile" }
        return check(i + 1)
      end
      local d = json.decode(text)
      r.tile:set { title = string.format("%s, %d PRs, %d issues", r.name, d.open_pr_counter or 0, d.open_issues_count or 0) }
      local branch = d.default_branch:gsub("[^%w._-]", function(c) return string.format("%%%02X", c:byte()) end)
      http.get(base .. r.name .. "/commits/" .. branch .. "/status", opts, function(code, body)
        -- The overall state is the first field. Decoding a big build matrix would not fit in memory.
        local state = code == 200 and not body:find('"total_count":0[,}]') and STATES[body:match('^%s*{"state":"(%a+)"')]
        local failed = code ~= 200 and code ~= 404
        r.tile:set { value = failed and "CI unknown" or state and state[1] or "No CI",
          active = state and state[2] ~= nil or false, color = state and state[2] or "tile" }
        check(i + 1)
      end)
    end)
  end
  check(1)
end

return {
  name = "Gitea",
  version = "1.0",
  description = "CI result of the default branch, open pull requests and issues (Gitea and Forgejo)",
  settings = {
    { key = "url", label = "URL, for example https://git.example.com", type = "text", default = "" },
    { key = "token", label = "Access token with read access to repositories", type = "secret", default = "" },
    { key = "repos", label = "Repositories, one per line: owner/repo", type = "lines", default = "" },
    { key = "interval_s", label = "Seconds between updates", type = "number", default = 60 },
  },
  start = start,
}

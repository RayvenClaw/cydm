-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local STATES = {
  SUCCESS = { "Passed", "good" }, FAILURE = { "Failed", "bad" }, ERROR = { "Failed", "bad" },
  PENDING = { "Running", "accent" }, EXPECTED = { "Running", "accent" },
}

local function stars(n)
  return n < 1000 and tostring(n) or string.format("%.1fk", n / 1000)
end

local function start(cfg)
  local list, parts = {}, {}
  local grid = ui.grid { cols = 1, row_h = 62 }
  for line in cfg.repos:gmatch("[^\r\n]+") do
    local owner, name = line:match("^%s*([%w-]+)/([%w._-]+)%s*$")
    if owner then
      local i = #list + 1
      list[i] = { id = owner .. "/" .. name, tile = ui.tile { parent = grid, title = owner .. "/" .. name, value = "..." } }
      parts[i] = string.format('r%d:repository(owner:"%s",name:"%s"){stargazerCount '
        .. "defaultBranchRef{target{...on Commit{statusCheckRollup{state}}}}}", i, owner, name)
    elseif line:match("%S") then
      log("Skipped, not owner/repo: " .. line)
    end
  end
  if #list == 0 or cfg.token == "" then
    ui.clear()
    ui.label { x = 12, y = 20, w = ui.width - 24, size = 20, text = "Enter a GitHub token and your repositories in the web GUI" }
    return
  end

  -- GraphQL returns just these fields for all repositories; one REST workflow run alone is 14 KB.
  local opts = {
    headers = { Authorization = "Bearer " .. cfg.token, ["Content-Type"] = "application/json", ["User-Agent"] = "cydm" },
    body = json.encode { query = "{" .. table.concat(parts, " ") .. "}" },
  }
  local function refresh()
    if not wifi.connected() then return timer.after(1000, refresh) end
    http.post("https://api.github.com/graphql", opts, function(status, text)
      timer.after(math.max(cfg.interval_s, 30) * 1000, refresh)
      if status == 401 then return ui.toast("GitHub rejected the token") end
      if status ~= 200 then return ui.toast("GitHub: " .. (status == 0 and text or status)) end
      local answer = json.decode(text)
      if not answer.data then return ui.toast("GitHub: " .. answer.errors[1].message) end
      for i, r in ipairs(list) do
        local d = answer.data["r" .. i]
        local commit = d and d.defaultBranchRef and d.defaultBranchRef.target
        local rollup = commit and commit.statusCheckRollup
        local state = rollup and STATES[rollup.state]
        r.tile:set {
          title = d and r.id .. ", " .. stars(d.stargazerCount) .. " stars" or r.id,
          value = not d and "Not found" or state and state[1] or "No CI",
          active = state ~= nil, color = state and state[2] or "tile",
        }
      end
    end)
  end
  refresh()
end

return {
  name = "GitHub",
  version = "1.0",
  description = "CI result of the newest commit on the default branch, and stars",
  settings = {
    { key = "token", label = "Access token (classic without scopes is enough for public repositories)", type = "secret", default = "" },
    { key = "repos", label = "Repositories, one per line: owner/repo", type = "lines", default = "" },
    { key = "interval_s", label = "Seconds between updates", type = "number", default = 120 },
  },
  start = start,
}

-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: (GPL-3.0-only WITH AdditionRef-CYD-M-exception) AND MIT
-- NerdMiner for CYD-M: a Bitcoin lottery miner.
-- Based on NerdMiner v2, https://github.com/bitmaker-hub/nerdminer_v2
-- Copyright (c) 2023 Bitmaker, MIT License (full text in src/miner.cpp of CYD-M).
-- Previous work: HAN Miner, Copyright (c) 2022 Valerio Vaccaro.
-- The steps below follow its stratum.cpp and calculateMiningData() in utils.cpp; the firmware hashes with its mining.cpp.

local DIFFICULTY = 0.00015 -- what NerdMiner asks for: a share every few seconds

local function unhex(s) return (s:gsub("%x%x", function(b) return string.char(tonumber(b, 16)) end)) end
local function hex(s) return (s:gsub(".", function(c) return string.format("%02x", c:byte()) end)) end
local function twice(s) return sha256(sha256(s)) end
-- Pools send numbers and the previous hash as words with the other byte order.
local function swap(s) return (s:gsub("....", string.reverse)) end

local function short(n)
  for _, u in ipairs { { 1e12, "T" }, { 1e9, "G" }, { 1e6, "M" }, { 1e3, "K" } } do
    if n >= u[1] then return string.format("%.2f%s", n / u[1], u[2]) end
  end
  return string.format(n < 1 and "%.4f" or "%.1f", n)
end

local function start(cfg)
  local w, h = ui.width, ui.height
  local address = cfg.address:gsub("%s", "")
  if address == "" then
    ui.label { x = 12, y = 20, w = w - 24, size = 20, text = "Enter your Bitcoin address in the web GUI" }
    ui.label { x = 12, y = h - 46, w = w - 24, size = 14, color = "muted", text = "Based on NerdMiner v2, github.com/\nbitmaker-hub/nerdminer_v2" }
    return
  end
  local rate = ui.label { x = 12, y = 2, w = 130, size = 48, text = "--" }
  local chart = ui.chart { x = 146, y = 8, w = w - 154, h = 50, points = 60, min = 0, max = 400 }
  ui.label { x = 12, y = 60, w = 48, size = 14, color = "muted", text = "KH/s" }
  local state = ui.label { x = 60, y = 60, w = w - 72, size = 14, align = "right", color = "muted", text = "" }
  local grid = ui.grid { y = 80, cols = 3, row_h = math.min(h - 128, 80) }
  local function tile(title) return ui.tile { parent = grid, title = title, value = "0" } end
  local shares, best, jobs = tile("Shares"), tile("Best"), tile("Templates")
  ui.label { x = 12, y = h - 24, w = w - 24, size = 14, color = "muted", text = "Based on NerdMiner v2 by Bitmaker" }

  local id, waiting = 0, {}
  local extra1, extra2_size, difficulty, accepted, rejected, templates
  local count = 0 -- of extranonce2: every template gets another one
  local heard = os.time()

  local function call(method, params, answered)
    id = id + 1
    waiting[id] = answered
    tcp.send(json.encode { id = id, method = method, params = params } .. "\n")
  end

  local function mine(p)
    local job, previous, coin1, coin2, branch, version, bits, time = table.unpack(p, 1, 8)
    count = count + 1
    local extra2 = string.format("%0" .. extra2_size * 2 .. "x", count)
    local root = twice(unhex(coin1 .. extra1 .. extra2 .. coin2))
    for _, other in ipairs(branch) do root = twice(root .. unhex(other)) end
    local header = swap(unhex(version)) .. swap(unhex(previous)) .. root .. swap(unhex(time)) .. swap(unhex(bits)) .. "\0\0\0\0"
    miner.start(header, difficulty, function(nonce)
      call("mining.submit", { address .. cfg.worker, job, extra2, time, string.format("%08x", nonce) }, function(ok)
        if ok then accepted = accepted + 1 else rejected = rejected + 1 end
        shares:set { value = accepted, title = rejected > 0 and rejected .. " refused" or "Shares",
          active = rejected > 0, color = rejected > 0 and "warn" or "tile" }
      end)
    end)
    templates = templates + 1
    jobs:set { value = templates }
  end

  accepted, rejected, templates = 0, 0, 0
  local connect
  local function again(why)
    miner.stop()
    state:set { text = why, color = "warn" }
    timer.after(15000, connect)
  end

  function connect()
    extra1, difficulty, waiting, heard = nil, DIFFICULTY, {}, os.time()
    state:set { text = "Connecting", color = "muted" }
    tcp.connect(cfg.pool, cfg.port, {
      on_open = function()
        call("mining.subscribe", { "NerdMinerV2/CYD-M" }, function(r)
          extra1, extra2_size = r[2], r[3]
          call("mining.authorize", { address .. cfg.worker, cfg.password }, function(ok)
            if not ok then
              tcp.close()
              return again("The pool refused the address")
            end
            state:set { text = cfg.pool, color = "good" }
          end)
          call("mining.suggest_difficulty", { DIFFICULTY })
        end)
      end,
      on_line = function(line)
        heard = os.time()
        local m = json.decode(line)
        if m.method == "mining.notify" then
          if extra1 then mine(m.params) end
        elseif m.method == "mining.set_difficulty" then
          difficulty = m.params[1]
        elseif m.id and waiting[m.id] then
          local answered = waiting[m.id]
          waiting[m.id] = nil
          answered(m.result)
        end
      end,
      on_close = function() again("Pool offline, trying again") end,
    })
  end
  connect()

  local last, since = miner.stats(), os.clock()
  timer.every(5000, function()
    local all, top = miner.stats()
    local t = os.clock()
    local speed = (all - last) / math.max(t - since, 1)
    rate:set { text = string.format("%.0f", speed) }
    chart:push(speed)
    last, since = all, t
    best:set { value = short(top) }
    -- As NerdMiner does: a pool that has been silent for long is gone without saying so.
    if extra1 and os.time() - heard > 600 then
      tcp.close()
      heard = os.time()
      again("The pool went silent")
    end
  end)
end

return {
  name = "NerdMiner",
  version = "1.0",
  description = "Solo Bitcoin lottery miner. Based on NerdMiner v2 by Bitmaker: github.com/bitmaker-hub/nerdminer_v2 (MIT)",
  settings = {
    { key = "address", label = "Your Bitcoin address (any reward goes there)", type = "text", default = "" },
    { key = "worker", label = "Added to the address, for example .kitchen", type = "text", default = "" },
    { key = "pool", label = "Pool", type = "text", default = "public-pool.io" },
    { key = "port", label = "Port", type = "number", default = 3333 },
    { key = "password", label = "Pool password", type = "text", default = "x" },
  },
  start = start,
}

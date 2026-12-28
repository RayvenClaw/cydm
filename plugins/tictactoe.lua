-- Copyright (C) 2026 RayvenClaw. Additional permission: see LICENSE-EXCEPTION.
-- SPDX-License-Identifier: GPL-3.0-only WITH AdditionRef-CYD-M-exception
local ROWS = { { 1, 2, 3 }, { 4, 5, 6 }, { 7, 8, 9 }, { 1, 4, 7 }, { 2, 5, 8 }, { 3, 6, 9 }, { 1, 5, 9 }, { 3, 5, 7 } }

local function start()
  local board, marks, buttons = {}, {}, {}
  local wins, losses, over, first = 0, 0, false, "X"
  local status = ui.label { x = 214, y = 12, w = ui.width - 220, size = 20, align = "center", text = "" }
  local tally = ui.label { x = 214, y = 76, w = ui.width - 220, size = 14, align = "center", color = "muted", text = "" }

  local function put(i, who)
    board[i] = who
    marks[i]:set { text = who, color = who == "X" and "accent" or "ink" }
  end

  -- The cell that completes a row for who, if there is one.
  local function winning(who)
    for _, r in ipairs(ROWS) do
      local mine, free = 0, nil
      for _, i in ipairs(r) do
        if board[i] == who then mine = mine + 1 elseif not board[i] then free = i end
      end
      if mine == 2 and free then return free end
    end
  end

  local function finished(who)
    for _, r in ipairs(ROWS) do
      if board[r[1]] == who and board[r[2]] == who and board[r[3]] == who then
        over = true
        for _, i in ipairs(r) do buttons[i]:set { color = who == "X" and 0x1F6F54 or 0x8A2A2A } end
        if who == "X" then wins = wins + 1 else losses = losses + 1 end
        status:set { text = who == "X" and "You win" or "You lose" }
        tally:set { text = "You " .. wins .. "\nCYD " .. losses }
        return true
      end
    end
    for i = 1, 9 do if not board[i] then return false end end
    over = true
    status:set { text = "Draw" }
    return true
  end

  local function reply()
    local free = {}
    for i = 1, 9 do if not board[i] then free[#free + 1] = i end end
    -- Beatable on purpose: it does not look ahead to forks.
    put(winning("O") or winning("X") or not board[5] and 5 or free[math.random(#free)], "O")
    finished("O")
  end

  for i = 1, 9 do
    local x, y = 6 + (i - 1) % 3 * 68, 5 + (i - 1) // 3 * 68
    buttons[i] = ui.button { x = x, y = y, w = 65, h = 65, text = "", on_click = function()
      if over or board[i] then return end
      put(i, "X")
      if not finished("X") then reply() end
    end }
    marks[i] = ui.label { x = x, y = y + 6, w = 65, size = 48, align = "center", text = "" }
  end

  local function reset()
    over = false
    for i = 1, 9 do
      board[i] = nil
      marks[i]:set { text = "" }
      buttons[i]:set { color = "tile" }
    end
    status:set { text = "You are X" }
    tally:set { text = "You " .. wins .. "\nCYD " .. losses }
    if first == "O" then reply() end
    first = first == "X" and "O" or "X"
  end
  ui.button { x = 214, y = 160, w = ui.width - 220, h = 46, text = "New game", on_click = reset }
  reset()
end

return { name = "Tic-tac-toe", version = "1.0", description = "You against the CYD, taking turns to start", start = start }
